use std::collections::HashMap;

use super::*;

fn lookup<'a>(m: &'a HashMap<&str, &str>) -> impl Fn(&str) -> Option<String> + 'a {
    |k| m.get(k).map(|v| v.to_string())
}

#[test]
fn config_minima_valida() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app, http://localhost:5173"),
    ]);
    let c = Config::from_lookup(lookup(&m)).unwrap();
    assert_eq!(c.port, 8080);
    assert_eq!(c.cors_origins.len(), 2);
    assert!(c.gemini.is_none());
}

#[test]
fn cors_ignora_barra_final_e_espacos() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        (
            "CORS_ORIGIN",
            " https://humanobill.vercel.app/ ,http://localhost:5173/",
        ),
    ]);
    let c = Config::from_lookup(lookup(&m)).unwrap();
    assert_eq!(c.cors_origins[0], "https://humanobill.vercel.app");
    assert_eq!(c.cors_origins[1], "http://localhost:5173");
}

#[test]
fn lembrete_desligado_sem_chave_ou_sem_remetente() {
    let base = [
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app"),
    ];
    let c = Config::from_lookup(lookup(&HashMap::from(base))).unwrap();
    assert!(c.resend.is_none() && c.cron_secret.is_none());
    let so_chave = HashMap::from([base[0], base[1], ("RESEND_API_KEY", "re_x")]);
    assert!(
        Config::from_lookup(lookup(&so_chave))
            .unwrap()
            .resend
            .is_none()
    );
    let so_from = HashMap::from([base[0], base[1], ("RESEND_FROM", "a@b.c")]);
    assert!(
        Config::from_lookup(lookup(&so_from))
            .unwrap()
            .resend
            .is_none()
    );
}

#[test]
fn segredo_e_chaves_vazios_ou_so_com_espacos_contam_como_nao_configurados() {
    for vazio in ["", "   ", "\t\n"] {
        let m = HashMap::from([
            ("DATABASE_URL", "postgres://x"),
            ("CORS_ORIGIN", "https://a.app"),
            ("RESEND_API_KEY", vazio),
            ("RESEND_FROM", vazio),
            ("CRON_SECRET", vazio),
        ]);
        let c = Config::from_lookup(lookup(&m)).unwrap();
        assert!(c.resend.is_none(), "{vazio:?}");
        assert!(c.cron_secret.is_none(), "{vazio:?}");
    }
    // Um só vazio já desliga o envio: não presume remetente nem chave.
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app"),
        ("RESEND_API_KEY", "re_x"),
        ("RESEND_FROM", "  "),
    ]);
    assert!(Config::from_lookup(lookup(&m)).unwrap().resend.is_none());
}

#[test]
fn lembrete_liga_com_chave_e_remetente_do_ambiente() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app/"),
        ("RESEND_API_KEY", "re_x"),
        ("RESEND_FROM", "HumanoBill <oi@exemplo.com>"),
        ("CRON_SECRET", "segredo"),
    ]);
    let c = Config::from_lookup(lookup(&m)).unwrap();
    let r = c.resend.unwrap();
    assert_eq!(r.from, "HumanoBill <oi@exemplo.com>");
    assert_eq!(r.base_url, ResendConfig::DEFAULT_BASE_URL);
    assert_eq!(c.cron_secret, Some(Secret("segredo".into())));
    assert_eq!(c.web_url, "https://a.app");
}

#[test]
fn web_url_explicita_vence_o_cors_e_segredos_ficam_fora_do_debug() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "http://localhost:5173"),
        ("WEB_URL", "https://humanobill.vercel.app/"),
        ("RESEND_API_KEY", "re_chave_secreta"),
        ("RESEND_FROM", "a@b.c"),
        ("CRON_SECRET", "cron_segredo"),
    ]);
    let c = Config::from_lookup(lookup(&m)).unwrap();
    assert_eq!(c.web_url, "https://humanobill.vercel.app");
    let dbg = format!("{c:?}");
    assert!(
        !dbg.contains("re_chave_secreta") && !dbg.contains("cron_segredo"),
        "{dbg}"
    );
}

fn base_whatsapp() -> HashMap<&'static str, &'static str> {
    HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app"),
        ("WHATSAPP_VERIFY_TOKEN", "combinado"),
        ("WHATSAPP_APP_SECRET", "segredo_do_app"),
        ("WHATSAPP_TOKEN", "token_da_graph"),
        ("WHATSAPP_PHONE_ID", "123456"),
    ])
}

#[test]
fn whatsapp_fica_desligado_sem_as_variaveis() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app"),
    ]);
    assert!(Config::from_lookup(lookup(&m)).unwrap().whatsapp.is_none());
}

#[test]
fn whatsapp_com_uma_variavel_faltando_ou_vazia_fica_desligado() {
    for faltando in [
        "WHATSAPP_VERIFY_TOKEN",
        "WHATSAPP_APP_SECRET",
        "WHATSAPP_TOKEN",
        "WHATSAPP_PHONE_ID",
    ] {
        let mut m = base_whatsapp();
        m.remove(faltando);
        assert!(
            Config::from_lookup(lookup(&m)).unwrap().whatsapp.is_none(),
            "sem {faltando}"
        );
        m.insert(faltando, "   ");
        assert!(
            Config::from_lookup(lookup(&m)).unwrap().whatsapp.is_none(),
            "{faltando} em branco"
        );
    }
}

#[test]
fn whatsapp_liga_com_as_quatro_variaveis_e_esconde_segredos_no_debug() {
    let mut m = base_whatsapp();
    m.insert("WHATSAPP_GRAPH_URL", "http://localhost:9/v1/");
    let c = Config::from_lookup(lookup(&m)).unwrap();
    let w = c.whatsapp.clone().unwrap();
    assert_eq!(w.phone_id, "123456");
    assert_eq!(w.graph_url, "http://localhost:9/v1");
    let dbg = format!("{c:?}");
    for segredo in ["combinado", "segredo_do_app", "token_da_graph"] {
        assert!(!dbg.contains(segredo), "{dbg}");
    }
    m.remove("WHATSAPP_GRAPH_URL");
    let w = Config::from_lookup(lookup(&m)).unwrap().whatsapp.unwrap();
    assert_eq!(w.graph_url, WhatsappConfig::DEFAULT_GRAPH_URL);
}

#[test]
fn falta_database_url() {
    let m = HashMap::from([("CORS_ORIGIN", "https://a.app")]);
    assert_eq!(
        Config::from_lookup(lookup(&m)).unwrap_err(),
        ConfigError::Missing("DATABASE_URL")
    );
}

#[test]
fn falta_cors_origin() {
    let m = HashMap::from([("DATABASE_URL", "postgres://x")]);
    assert_eq!(
        Config::from_lookup(lookup(&m)).unwrap_err(),
        ConfigError::Missing("CORS_ORIGIN")
    );
}

#[test]
fn porta_invalida() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app"),
        ("PORT", "abc"),
    ]);
    assert_eq!(
        Config::from_lookup(lookup(&m)).unwrap_err(),
        ConfigError::Invalid("PORT")
    );
}

#[test]
fn gemini_com_modelo_padrao() {
    let m = HashMap::from([
        ("DATABASE_URL", "postgres://x"),
        ("CORS_ORIGIN", "https://a.app"),
        ("GEMINI_API_KEY", "k"),
    ]);
    let c = Config::from_lookup(lookup(&m)).unwrap();
    assert_eq!(c.gemini.unwrap().model, GeminiConfig::DEFAULT_MODEL);
}
