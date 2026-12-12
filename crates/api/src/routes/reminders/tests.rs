use axum::{body::Body, http::Request};
use chrono::TimeZone;
use http_body_util::BodyExt;
use humanobill_core::{Analysis, AnalysisSource, ExtractedBill};
use serde_json::Value;
use std::path::PathBuf;
use tower::ServiceExt;

use super::super::new_analysis;
use super::*;
use crate::mailer::{FakeMailer, MailError};
use crate::repo::MemRepo;

const SEGREDO: &str = "segredo-do-cron";
const EMAIL: &str = "maria@exemplo.com";

struct Ctx {
    app: Router,
    repo: Arc<MemRepo>,
    mailer: Arc<FakeMailer>,
}

fn montar(mailer: Arc<FakeMailer>, com_mailer: bool, segredo: Option<&str>) -> Ctx {
    let repo = Arc::new(MemRepo::default());
    let m: Option<Arc<dyn Mailer>> = if com_mailer {
        Some(mailer.clone())
    } else {
        None
    };
    let app = router(
        ReminderState {
            repo: repo.clone(),
            mailer: m,
            cron_secret: segredo.map(String::from),
            web_url: "https://humanobill.exemplo".into(),
        },
        None,
    );
    Ctx { app, repo, mailer }
}

fn ctx() -> Ctx {
    montar(Arc::new(FakeMailer::default()), true, Some(SEGREDO))
}

fn bill() -> ExtractedBill {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/extracted/telecom-1.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

async fn guardar(c: &Ctx) -> Analysis {
    let a = new_analysis(bill(), AnalysisSource::Demo);
    crate::repo::Repo::insert(&*c.repo, &a).await.unwrap();
    a
}

async fn enviar(c: &Ctx, req: Request<Body>) -> (StatusCode, Value, String) {
    let resp = c.app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let raw = String::from_utf8_lossy(&bytes).to_string();
    (
        status,
        serde_json::from_str(&raw).unwrap_or(Value::Null),
        raw,
    )
}

async fn agendar(c: &Ctx, corpo: Value) -> (StatusCode, Value, String) {
    let req = Request::post("/reminders")
        .header("content-type", "application/json")
        .body(Body::from(corpo.to_string()))
        .unwrap();
    enviar(c, req).await
}

fn pedido(a: &Analysis, email: &str, consent: bool) -> Value {
    json!({"analysis_id": a.id, "email": email, "consent": consent})
}

async fn cancelar(c: &Ctx, token: &str) -> (StatusCode, Value, String) {
    enviar(
        c,
        Request::get(format!("/reminders/{token}/cancel"))
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

async fn rodar_rotina(c: &Ctx, segredo: Option<&str>) -> (StatusCode, Value, String) {
    let mut req = Request::post("/internal/reminders/dispatch");
    if let Some(s) = segredo {
        req = req.header("x-cron-secret", s);
    }
    enviar(c, req.body(Body::empty()).unwrap()).await
}

/// Faz o único lembrete guardado vencer hoje.
fn vencer_hoje(c: &Ctx) {
    let mut all = c.repo.reminders();
    assert_eq!(all.len(), 1);
    let mut r = all.remove(0);
    r.due_at = Utc::now() - Duration::hours(1);
    let repo = c.repo.clone();
    // MemRepo troca pelo analysis_id.
    futures_lite_block(async move {
        crate::repo::Repo::upsert_reminder(&*repo, &r)
            .await
            .unwrap()
    });
}

fn futures_lite_block<F: std::future::Future>(f: F) -> F::Output {
    tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(f))
}

// ---- RF18 ----

#[tokio::test(flavor = "multi_thread")]
async fn lembrete_agendado_responde_a_data_e_guarda_o_pedido() {
    let c = ctx();
    let a = guardar(&c).await;
    let (st, v, _) = agendar(&c, pedido(&a, EMAIL, true)).await;
    assert_eq!(st, StatusCode::CREATED);
    let due = DateTime::parse_from_rfc3339(v["due_at"].as_str().unwrap()).unwrap();
    let esperado = Utc::now() + Duration::days(29);
    assert!((due.with_timezone(&Utc) - esperado).num_minutes().abs() < 5);
    let guardados = c.repo.reminders();
    assert_eq!(guardados.len(), 1);
    assert_eq!(guardados[0].email, EMAIL);
    assert_eq!(guardados[0].analysis_id.to_string(), a.id);
}

#[tokio::test(flavor = "multi_thread")]
async fn confirmacao_leva_o_link_de_cancelamento_e_a_data() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    let enviados = c.mailer.sent();
    assert_eq!(enviados.len(), 1);
    let token = &c.repo.reminders()[0].token;
    assert_eq!(enviados[0].to, EMAIL);
    assert!(enviados[0].text.contains(&format!(
        "https://humanobill.exemplo/lembrete/cancelar/{token}"
    )));
    assert!(enviados[0].text.contains("Vamos te avisar em"));
}

#[tokio::test(flavor = "multi_thread")]
async fn envio_do_lembrete_manda_o_link_e_apaga_o_email() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    vencer_hoje(&c);
    let (st, v, _) = rodar_rotina(&c, Some(SEGREDO)).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v, json!({"sent": 1, "failed": 0, "dropped": 0}));
    let enviados = c.mailer.sent();
    assert_eq!(enviados.len(), 2); // confirmação + aviso
    let aviso = &enviados[1];
    assert_eq!(aviso.to, EMAIL);
    assert!(
        aviso
            .text
            .contains(&format!("https://humanobill.exemplo/r/{}", a.id))
    );
    assert!(aviso.text.contains("Próximos passos"));
    assert!(c.repo.reminders().is_empty(), "e-mail precisa ser apagado");
}

#[tokio::test(flavor = "multi_thread")]
async fn rotina_ignora_lembrete_que_ainda_nao_venceu() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    let (_, v, _) = rodar_rotina(&c, Some(SEGREDO)).await;
    assert_eq!(v, json!({"sent": 0, "failed": 0, "dropped": 0}));
    assert_eq!(c.mailer.sent().len(), 1); // só a confirmação
    assert_eq!(c.repo.reminders().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn email_invalido_mostra_a_mensagem_e_nao_guarda() {
    let c = ctx();
    let a = guardar(&c).await;
    let (st, v, _) = agendar(&c, pedido(&a, "maria@", true)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "invalid_email");
    assert_eq!(v["error"]["message"], "Informe um e-mail válido");
    assert!(c.repo.reminders().is_empty() && c.mailer.sent().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn sem_consentimento_recusa_e_nao_guarda() {
    let c = ctx();
    let a = guardar(&c).await;
    let (st, v, _) = agendar(&c, pedido(&a, EMAIL, false)).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "consent_required");
    let (st, v, _) = agendar(&c, json!({"analysis_id": a.id, "email": EMAIL})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"]["code"], "invalid_body");
    assert!(c.repo.reminders().is_empty() && c.mailer.sent().is_empty());
}

// ---- RF19 ----

#[tokio::test(flavor = "multi_thread")]
async fn cancelamento_pelo_link_apaga_o_registro() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    let token = c.repo.reminders()[0].token.clone();
    let (st, v, _) = cancelar(&c, &token).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["message"], "Lembrete cancelado e e-mail apagado");
    assert!(c.repo.reminders().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn token_invalido_e_token_ja_cancelado_tem_a_mesma_resposta() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    let token = c.repo.reminders()[0].token.clone();
    cancelar(&c, &token).await;
    let (st1, v1, raw1) = cancelar(&c, &token).await; // já cancelado
    let (st2, v2, raw2) = cancelar(&c, "nao-existe").await; // inexistente
    assert_eq!(st1, StatusCode::NOT_FOUND);
    assert_eq!((st1, &v1, &raw1), (st2, &v2, &raw2));
    assert_eq!(
        v1["error"]["message"],
        "Este lembrete não existe ou já foi cancelado"
    );
}

// ---- segurança da rotina diária ----

#[tokio::test(flavor = "multi_thread")]
async fn rotina_exige_o_segredo_certo() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    vencer_hoje(&c);
    for s in [
        None,
        Some(""),
        Some("errado"),
        Some("segredo-do-cron "),
        Some("segredo-do-cro"),
    ] {
        let (st, _, _) = rodar_rotina(&c, s).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED, "{s:?}");
    }
    assert_eq!(c.mailer.sent().len(), 1, "nada enviado sem o segredo");
    assert_eq!(c.repo.reminders().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn rotina_fica_desligada_sem_cron_secret() {
    let c = montar(Arc::new(FakeMailer::default()), true, None);
    // Mesmo mandando um cabeçalho vazio, não passa.
    let (st, _, _) = rodar_rotina(&c, Some("")).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
}

#[tokio::test(flavor = "multi_thread")]
async fn segredo_configurado_vazio_nunca_autoriza() {
    for configurado in ["", "   ", "\t"] {
        let c = montar(Arc::new(FakeMailer::default()), true, Some(configurado));
        let a = guardar(&c).await;
        agendar(&c, pedido(&a, EMAIL, true)).await;
        vencer_hoje(&c);
        // Sem cabeçalho, vazio ou igual ao segredo configurado: nunca 200.
        for enviado in [None, Some(""), Some(configurado)] {
            let (st, _, _) = rodar_rotina(&c, enviado).await;
            assert!(
                st == StatusCode::SERVICE_UNAVAILABLE || st == StatusCode::UNAUTHORIZED,
                "{configurado:?} / {enviado:?} => {st}"
            );
        }
        assert_eq!(c.mailer.sent().len(), 1, "nada enviado além da confirmação");
        assert_eq!(c.repo.reminders().len(), 1);
    }
}

#[test]
fn comparacao_em_tempo_constante() {
    assert!(constant_time_eq(b"abc", b"abc"));
    assert!(!constant_time_eq(b"abc", b"abd"));
    assert!(!constant_time_eq(b"abc", b"abcd"));
    assert!(!constant_time_eq(b"abc", b""));
}

// ---- configuração e falhas ----

#[tokio::test(flavor = "multi_thread")]
async fn sem_servico_de_email_o_erro_e_claro_e_a_api_segue() {
    let c = montar(Arc::new(FakeMailer::default()), false, Some(SEGREDO));
    let a = guardar(&c).await;
    let (st, v, _) = agendar(&c, pedido(&a, EMAIL, true)).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(v["error"]["code"], "reminders_unavailable");
    assert!(c.repo.reminders().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn falha_na_confirmacao_desfaz_e_nao_guarda_o_email() {
    let c = montar(Arc::new(FakeMailer::failing()), true, Some(SEGREDO));
    let a = guardar(&c).await;
    let (st, v, raw) = agendar(&c, pedido(&a, EMAIL, true)).await;
    assert_eq!(st, StatusCode::BAD_GATEWAY);
    assert_eq!(v["error"]["code"], "email_failed");
    assert!(!raw.contains(EMAIL));
    assert!(c.repo.reminders().is_empty());
}

/// Agenda com o mailer bom, vence o lembrete e roda a rotina com um mailer que falha com `erro`.
async fn rotina_com_falha(erro: MailError) -> (Ctx, StatusCode, Value, String) {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    vencer_hoje(&c);
    let c2 = Ctx {
        app: router(
            ReminderState {
                repo: c.repo.clone(),
                mailer: Some(Arc::new(FakeMailer::failing_with(erro))),
                cron_secret: Some(SEGREDO.into()),
                web_url: "https://humanobill.exemplo".into(),
            },
            None,
        ),
        repo: c.repo.clone(),
        mailer: c.mailer.clone(),
    };
    let (st, v, raw) = rodar_rotina(&c2, Some(SEGREDO)).await;
    (c, st, v, raw)
}

#[tokio::test(flavor = "multi_thread")]
async fn falha_transitoria_no_envio_mantem_a_linha_para_a_proxima_rodada() {
    for erro in [
        MailError::Unavailable,
        MailError::Rejected(408),
        MailError::Rejected(429),
        MailError::Rejected(500),
        MailError::Rejected(503),
    ] {
        let (c, st, v, _) = rotina_com_falha(erro.clone()).await;
        assert_eq!(st, StatusCode::OK, "{erro:?}");
        assert_eq!(v, json!({"sent": 0, "failed": 1, "dropped": 0}), "{erro:?}");
        assert_eq!(c.repo.reminders().len(), 1, "{erro:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn recusa_permanente_apaga_a_linha_e_o_email_em_vez_de_retentar() {
    for status in [400, 403, 422] {
        let (c, st, v, raw) = rotina_com_falha(MailError::Rejected(status)).await;
        assert_eq!(st, StatusCode::OK, "{status}");
        assert_eq!(v, json!({"sent": 0, "failed": 0, "dropped": 1}), "{status}");
        assert!(
            c.repo.reminders().is_empty(),
            "e-mail precisa ser apagado ({status})"
        );
        assert!(!raw.contains("maria@"), "{raw}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn analise_inexistente_e_expirada() {
    let c = ctx();
    let outra = new_analysis(bill(), AnalysisSource::Demo);
    let (st, _, _) = agendar(&c, pedido(&outra, EMAIL, true)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _, _) = agendar(
        &c,
        json!({"analysis_id": "lixo", "email": EMAIL, "consent": true}),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let mut velha = new_analysis(bill(), AnalysisSource::Demo);
    velha.expires_at = (Utc::now() - Duration::days(1)).to_rfc3339();
    crate::repo::Repo::insert(&*c.repo, &velha).await.unwrap();
    let (st, v, _) = agendar(&c, pedido(&velha, EMAIL, true)).await;
    assert_eq!(st, StatusCode::GONE);
    assert_eq!(v["error"]["code"], "expired");
}

#[tokio::test(flavor = "multi_thread")]
async fn novo_pedido_na_mesma_analise_troca_o_lembrete() {
    let c = ctx();
    let a = guardar(&c).await;
    agendar(&c, pedido(&a, EMAIL, true)).await;
    let antigo = c.repo.reminders()[0].token.clone();
    agendar(&c, pedido(&a, "joao@exemplo.com", true)).await;
    let todos = c.repo.reminders();
    assert_eq!(todos.len(), 1);
    assert_eq!(todos[0].email, "joao@exemplo.com");
    let (st, _, _) = cancelar(&c, &antigo).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

// ---- privacidade ----

#[tokio::test(flavor = "multi_thread")]
async fn respostas_nunca_trazem_o_email() {
    let c = ctx();
    let a = guardar(&c).await;
    let (_, _, ok) = agendar(&c, pedido(&a, EMAIL, true)).await;
    let (_, _, ruim) = agendar(&c, pedido(&a, "maria@", true)).await;
    let (_, _, sem_consent) = agendar(&c, pedido(&a, EMAIL, false)).await;
    let token = c.repo.reminders()[0].token.clone();
    let (_, _, canc) = cancelar(&c, &token).await;
    vencer_hoje_se_existir(&c);
    let (_, _, rotina) = rodar_rotina(&c, Some(SEGREDO)).await;
    for raw in [ok, ruim, sem_consent, canc, rotina] {
        assert!(!raw.contains("maria@"), "{raw}");
    }
}

fn vencer_hoje_se_existir(c: &Ctx) {
    if !c.repo.reminders().is_empty() {
        vencer_hoje(c);
    }
}

#[test]
fn debug_do_lembrete_e_do_pedido_nao_mostra_o_email() {
    let r = Reminder {
        token: "tok-secreto".into(),
        analysis_id: Uuid::nil(),
        email: EMAIL.into(),
        due_at: Utc::now(),
    };
    let d = format!("{r:?}");
    assert!(!d.contains("maria") && !d.contains("tok-secreto"), "{d}");
    let p = ReminderRequest {
        analysis_id: "x".into(),
        email: EMAIL.into(),
        consent: true,
    };
    assert!(!format!("{p:?}").contains("maria"));
}

// ---- regras puras ----

#[test]
fn email_valido_e_invalido() {
    for ok in [
        "maria@exemplo.com",
        "a.b+c@sub.exemplo.com.br",
        "x_y@a-b.co",
    ] {
        assert!(valid_email(ok), "{ok}");
    }
    for ruim in [
        "",
        "maria@",
        "@exemplo.com",
        "maria",
        "maria@exemplo",
        "maria@exemplo.",
        "maria@.com",
        "ma ria@exemplo.com",
        " maria@exemplo.com",
        "maria@exemplo.com\n",
        "maria@@exemplo.com",
        "maria..x@exemplo.com",
        ".maria@exemplo.com",
        "maria@-exemplo.com",
        "maria@exemplo.c",
        "maria@exemplo.com, outro@exemplo.com",
        "<maria@exemplo.com>",
    ] {
        assert!(!valid_email(ruim), "{ruim:?}");
    }
    assert!(!valid_email(&format!("{}@exemplo.com", "a".repeat(65))));
    assert!(!valid_email(&format!("a@{}.com", "b".repeat(250))));
}

#[test]
fn data_do_aviso_respeita_o_prazo_e_a_retencao() {
    let t0 = Utc.with_ymd_and_hms(2026, 11, 10, 12, 0, 0).unwrap();
    // Análise nova: expira em 30 dias; avisa 1 dia antes (nunca depois de sumir).
    assert_eq!(
        due_date(t0, t0 + Duration::days(30)),
        t0 + Duration::days(29)
    );
    // Análise com muito tempo de sobra: vale o prazo da empresa (30 dias).
    assert_eq!(
        due_date(t0, t0 + Duration::days(90)),
        t0 + Duration::days(30)
    );
    // Análise quase expirando: nunca no passado.
    assert_eq!(due_date(t0, t0 + Duration::hours(5)), t0);
}

#[test]
fn data_em_formato_brasileiro_no_fuso_de_brasilia() {
    let t = Utc.with_ymd_and_hms(2026, 12, 10, 1, 0, 0).unwrap(); // 22h do dia 9 em BRT
    assert_eq!(br_date(t), "09/12/2026");
    let t = Utc.with_ymd_and_hms(2026, 12, 10, 15, 0, 0).unwrap();
    assert_eq!(br_date(t), "10/12/2026");
}

#[test]
fn tokens_sao_longos_e_unicos() {
    let (a, b) = (new_token(), new_token());
    assert_eq!(a.len(), 64);
    assert_ne!(a, b);
}
