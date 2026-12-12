//! Rotas HTTP (docs/04 — API).

use std::{path::PathBuf, sync::Arc};

use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Multipart, Path, State, multipart::MultipartRejection},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{Duration, Utc};
use humanobill_core::{Analysis, AnalysisSource, Answers, ExtractedBill, validate_bill};
use humanobill_extract::BillExtractor;
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::{error::ApiError, repo::Repo, upload};

mod compare;
pub mod reminders;
mod stats;
pub mod whatsapp;

pub const RETENTION_DAYS: i64 = 30;

#[derive(Clone)]
pub struct AppState {
    pub repo: Arc<dyn Repo>,
    pub extractor: Option<Arc<dyn BillExtractor>>,
    pub fixtures_dir: PathBuf,
    /// `None` desliga o rate limit (testes que não exercitam o limite).
    pub limits: Option<crate::limits::Limits>,
}

pub fn router(state: AppState) -> Router {
    let upload_route =
        post(create_upload).layer(DefaultBodyLimit::max(upload::MAX_BYTES + 64 * 1024));
    let (upload_route, writes) = match state.limits {
        Some(l) => {
            let (up, up_cfg) = crate::limits::layer(l.upload_burst, l.upload_refill);
            let (wr, wr_cfg) = crate::limits::layer(l.write_burst, l.write_refill);
            if tokio::runtime::Handle::try_current().is_ok() {
                crate::limits::spawn_cleanup(vec![up_cfg, wr_cfg]);
            }
            (upload_route.layer(up), Some(wr))
        }
        None => (upload_route, None),
    };
    let writes_router = Router::new()
        .route("/analyses/demo/{sample}", post(create_demo))
        .route("/analyses/{id}", get(get_analysis).patch(patch_analysis))
        .route("/analyses/{id}/dispute", post(create_dispute))
        .route("/comparisons", post(compare::create_comparison));
    let writes_router = match writes {
        Some(l) => writes_router.layer(l),
        None => writes_router,
    };
    Router::new()
        .route("/health", get(health))
        .route("/stats", stats::route(state.repo.clone()))
        .route("/analyses", upload_route)
        .merge(writes_router)
        .with_state(state)
}

/// Keep-alive e warm-up. Faz `select 1` para manter o banco ativo.
async fn health(State(s): State<AppState>) -> impl IntoResponse {
    let version = env!("CARGO_PKG_VERSION");
    match s.repo.ping().await {
        Ok(()) => (
            StatusCode::OK,
            Json(json!({"status": "ok", "version": version, "db": "ok"})),
        ),
        Err(e) => {
            tracing::error!(error = %e, "health: banco indisponível");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({"status": "degraded", "version": version, "db": "down"})),
            )
        }
    }
}

pub(crate) fn new_analysis(bill: ExtractedBill, source: AnalysisSource) -> Analysis {
    let answers = Answers::new();
    let eval = humanobill_rules::evaluate(&bill, &answers);
    let recoverable_cents = humanobill_rules::recoverable_cents(&eval.findings, None);
    let now = Utc::now();
    Analysis {
        id: Uuid::new_v4().to_string(),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::days(RETENTION_DAYS)).to_rfc3339(),
        source,
        bill,
        answers,
        paid: None,
        findings: eval.findings,
        questions: eval.questions,
        recoverable_cents,
        rules_version: humanobill_rules::RULES_VERSION.into(),
    }
}

/// Lê e valida uma fatura de exemplo pré-extraída (sem IA) e monta a análise, sem gravar.
/// Compartilhada pela rota de demo e pelo bot do WhatsApp (e seu simulador).
pub(crate) async fn analysis_from_sample(
    fixtures_dir: &std::path::Path,
    sample: &str,
) -> Result<Analysis, ApiError> {
    // Evita path traversal: só [a-z0-9-].
    if sample.is_empty()
        || !sample
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Exemplo não encontrado",
        ));
    }
    let path = fixtures_dir
        .join("extracted")
        .join(format!("{sample}.json"));
    let raw = tokio::fs::read_to_string(&path)
        .await
        .map_err(|_| ApiError::new(StatusCode::NOT_FOUND, "not_found", "Exemplo não encontrado"))?;
    let bill: ExtractedBill = serde_json::from_str(&raw).map_err(|e| {
        tracing::error!(%sample, error = %e, "fixture inválida");
        ApiError::internal()
    })?;
    if !validate_bill(&bill).is_empty() {
        tracing::error!(%sample, "fixture inconsistente");
        return Err(ApiError::internal());
    }
    Ok(new_analysis(bill, AnalysisSource::Demo))
}

/// RF01: cria uma análise a partir de uma fatura de exemplo pré-extraída (sem IA).
async fn create_demo(
    State(s): State<AppState>,
    Path(sample): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let analysis = analysis_from_sample(&s.fixtures_dir, &sample).await?;
    s.repo.insert(&analysis).await?;
    tracing::info!(id = %analysis.id, %sample, "análise demo criada");
    Ok((StatusCode::CREATED, Json(analysis)))
}

/// Traduz o erro do multipart pela causa real, que o próprio Axum já classifica:
/// limite de tamanho excedido vira 413; corpo malformado ou truncado vira 400.
fn multipart_error(e: axum::extract::multipart::MultipartError) -> ApiError {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::new(
            StatusCode::PAYLOAD_TOO_LARGE,
            "too_large",
            "O arquivo deve ter até 10 MB",
        )
    } else {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_file",
            "Não consegui ler o envio. Tente enviar o arquivo de novo",
        )
    }
}

/// RF02 + RF03: upload de fatura real com consentimento obrigatório.
/// O arquivo existe só em memória durante a requisição (RNF04).
async fn create_upload(
    State(s): State<AppState>,
    form: Result<Multipart, MultipartRejection>,
) -> Result<impl IntoResponse, ApiError> {
    // Sem multipart válido (Content-Type errado ou sem boundary), o Axum responderia
    // texto puro; aqui vira o erro JSON padrão da API.
    let mut form = form.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_file",
            "Envie a fatura como arquivo, em um formulário (multipart)",
        )
    })?;
    let mut file: Option<Vec<u8>> = None;
    let mut consent = false;
    while let Some(field) = form.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("file") => {
                let bytes = field.bytes().await.map_err(multipart_error)?;
                file = Some(bytes.to_vec());
            }
            Some("consent") => consent = field.text().await.map(|t| t == "true").unwrap_or(false),
            _ => {}
        }
    }
    if !consent {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "consent_required",
            "É preciso concordar com o aviso antes de enviar",
        ));
    }
    let bytes = file.ok_or_else(|| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_file",
            "Envie um PDF ou uma foto (JPG, PNG)",
        )
    })?;
    let analysis = upload::analyze_upload(&s.repo, s.extractor.as_ref(), bytes).await?;
    Ok((StatusCode::CREATED, Json(analysis)))
}

/// Corpo do PATCH: respostas às perguntas (RF09) e se a fatura já foi paga (RF10).
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct PatchBody {
    /// Substitui as respostas atuais. Só ids de perguntas existentes são aceitos.
    #[serde(default)]
    answers: Option<Answers>,
    /// `null` explícito volta para "não informado".
    #[serde(default, deserialize_with = "deserialize_some")]
    paid: Option<Option<bool>>,
    /// RF05: fatura corrigida pelo usuário (substitui a leitura da IA).
    #[serde(default)]
    bill: Option<ExtractedBill>,
}

/// Distingue campo ausente (`None`) de `null` (`Some(None)`).
fn deserialize_some<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

/// RF09 + RF10: salva respostas/pagamento e reavalia SÓ o motor (sem IA).
async fn patch_analysis(
    State(s): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<PatchBody>, axum::extract::rejection::JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(body) = body.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Dados enviados inválidos",
        )
    })?;
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let stored = s.repo.get(id).await?.ok_or_else(ApiError::not_found)?;
    if stored.expires_at <= Utc::now() {
        return Err(ApiError::new(
            StatusCode::GONE,
            "expired",
            "Este resultado expirou. Analise de novo",
        ));
    }
    let mut a = stored.analysis;

    if let Some(answers) = body.answers {
        // Perguntas possíveis: as da avaliação sem respostas + as já emitidas.
        let base = humanobill_rules::evaluate(&a.bill, &Answers::new());
        let known: std::collections::BTreeSet<&str> = base
            .questions
            .iter()
            .chain(a.questions.iter())
            .map(|q| q.id.as_str())
            .collect();
        if let Some(bad) = answers.keys().find(|k| !known.contains(k.as_str())) {
            tracing::warn!(question = %bad, "resposta para pergunta inexistente");
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "unknown_question",
                "Resposta para uma pergunta que não existe nesta análise",
            ));
        }
        a.answers = answers;
    }
    if let Some(paid) = body.paid {
        a.paid = paid;
    }
    if let Some(bill) = body.bill {
        if bill.kind != a.bill.kind {
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_correction",
                "Não é possível trocar o tipo da conta",
            ));
        }
        // Soma divergente é permitida (vira o achado de soma); o resto precisa ser consistente.
        let blocking: Vec<_> = validate_bill(&bill)
            .into_iter()
            .filter(|i| !matches!(i, humanobill_core::ValidationIssue::SumMismatch { .. }))
            .collect();
        if !blocking.is_empty() {
            tracing::warn!(issues = blocking.len(), "correção inconsistente");
            return Err(ApiError::new(
                StatusCode::BAD_REQUEST,
                "invalid_correction",
                "Os dados corrigidos estão inconsistentes. Confira os campos",
            ));
        }
        a.bill = bill;
    }

    let eval = humanobill_rules::evaluate(&a.bill, &a.answers);
    a.recoverable_cents = humanobill_rules::recoverable_cents(&eval.findings, a.paid);
    a.findings = eval.findings;
    a.questions = eval.questions;
    a.rules_version = humanobill_rules::RULES_VERSION.into();
    s.repo.update(&a).await?;
    tracing::info!(id = %a.id, answers = a.answers.len(), "análise reavaliada");
    Ok(Json(a))
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct DisputeBody {
    finding_ids: Vec<String>,
    #[serde(default)]
    protocol: Option<String>,
}

/// RF11 + RF12: contestação pronta (template determinístico, sem IA) + onde reclamar.
async fn create_dispute(
    State(s): State<AppState>,
    Path(id): Path<String>,
    body: Result<Json<DisputeBody>, axum::extract::rejection::JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(body) = body.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Dados enviados inválidos",
        )
    })?;
    // O protocolo nunca vai para log nem para a mensagem de erro (RNF13).
    if let Some(p) = &body.protocol
        && !humanobill_rules::dispute::protocol_is_valid(p.trim())
    {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_protocol",
            "Protocolo inválido: use só números e hífen (até 30)",
        ));
    }
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let stored = s.repo.get(id).await?.ok_or_else(ApiError::not_found)?;
    if stored.expires_at <= Utc::now() {
        return Err(ApiError::new(
            StatusCode::GONE,
            "expired",
            "Este resultado expirou. Analise de novo",
        ));
    }
    let a = stored.analysis;
    let mut selected = Vec::with_capacity(body.finding_ids.len());
    for fid in &body.finding_ids {
        let f = a.findings.iter().find(|f| &f.id == fid).ok_or_else(|| {
            ApiError::new(
                StatusCode::BAD_REQUEST,
                "unknown_finding",
                "Um dos problemas selecionados não existe nesta análise",
            )
        })?;
        if !selected
            .iter()
            .any(|x: &&humanobill_core::Finding| x.id == f.id)
        {
            selected.push(f);
        }
    }
    use humanobill_rules::dispute::{DisputeError, build, call_script};
    let dispute =
        build(&a.bill, &selected, a.paid, body.protocol.as_deref()).map_err(|e| match e {
            DisputeError::Empty => ApiError::new(
                StatusCode::BAD_REQUEST,
                "empty_selection",
                "Selecione pelo menos um problema para contestar",
            ),
            DisputeError::NotDisputable(_) => ApiError::new(
                StatusCode::BAD_REQUEST,
                "not_disputable",
                "Um item marcado como \"tudo certo\" não pode ser contestado",
            ),
        })?;
    // RF17: o roteiro de ligação sai junto da contestação.
    let call_script = call_script(&a.bill, &selected, a.paid);
    tracing::info!(id = %a.id, findings = selected.len(), "contestação gerada");
    Ok(Json(humanobill_core::DisputeResult {
        dispute,
        call_script,
    }))
}

/// RF13 + RF14: reabrir resultado; 410 se expirou.
async fn get_analysis(
    State(s): State<AppState>,
    Path(id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    let id = Uuid::parse_str(&id).map_err(|_| ApiError::not_found())?;
    let stored = s.repo.get(id).await?.ok_or_else(ApiError::not_found)?;
    if stored.expires_at <= Utc::now() {
        return Err(ApiError::new(
            StatusCode::GONE,
            "expired",
            "Este resultado expirou. Analise de novo",
        ));
    }
    Ok(Json(stored.analysis))
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod edge_tests;
