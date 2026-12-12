//! RF18/RF19: lembrete opcional por e-mail no fim do prazo de resposta da empresa.
//!
//! Privacidade: o e-mail nunca aparece em log, em erro ou em resposta. Ele é
//! apagado ao enviar o aviso e ao cancelar, e some junto com a análise (30 dias).

use std::sync::Arc;

use axum::{
    Json, Router,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
};
use chrono::{DateTime, Duration, FixedOffset, Utc};
use humanobill_core::{ReminderCreated, ReminderRequest};
use serde_json::json;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::{
    error::ApiError,
    limits::Limits,
    mailer::{Mailer, Message},
    repo::{Reminder, Repo},
};

/// Prazo de resposta da empresa (docs/02, RF18).
const COMPANY_DEADLINE_DAYS: i64 = 30;
/// O aviso sai pelo menos 1 dia antes de a análise expirar: o link ainda abre.
const SAFETY_MARGIN_DAYS: i64 = 1;
/// Quantos lembretes a rotina diária envia por chamada.
const DISPATCH_BATCH: i64 = 200;
const EMAIL_MAX_LEN: usize = 254;

/// Estado só do lembrete. Fica fora de `AppState` para a API seguir subindo
/// (e as outras rotas funcionando) sem as variáveis do Resend.
#[derive(Clone)]
pub struct ReminderState {
    pub repo: Arc<dyn Repo>,
    /// `None` = sem `RESEND_API_KEY`/`RESEND_FROM`: criar lembrete responde 503.
    pub mailer: Option<Arc<dyn Mailer>>,
    /// `None` = sem `CRON_SECRET`: a rotina diária fica desligada (503).
    pub cron_secret: Option<String>,
    /// Endereço público do front, sem barra final.
    pub web_url: String,
}

pub fn router(state: ReminderState, limits: Option<Limits>) -> Router {
    let public = Router::new()
        .route("/reminders", post(create_reminder))
        .route("/reminders/{token}/cancel", get(cancel_reminder));
    let public = match limits {
        Some(l) => {
            let (layer, cfg) = crate::limits::layer(l.write_burst, l.write_refill);
            if tokio::runtime::Handle::try_current().is_ok() {
                crate::limits::spawn_cleanup(vec![cfg]);
            }
            public.layer(layer)
        }
        None => public,
    };
    Router::new()
        .route("/internal/reminders/dispatch", post(dispatch))
        .merge(public)
        .with_state(state)
}

/// Validação simples e estrita o bastante para não mandar e-mail a lixo.
pub(super) fn valid_email(email: &str) -> bool {
    if email.len() > EMAIL_MAX_LEN || email != email.trim() {
        return false;
    }
    let Some((local, domain)) = email.split_once('@') else {
        return false;
    };
    let local_ok = !local.is_empty()
        && local.len() <= 64
        && !local.starts_with('.')
        && !local.ends_with('.')
        && !local.contains("..")
        && local
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+/=?^_`{|}~.-".contains(c));
    let labels: Vec<&str> = domain.split('.').collect();
    let domain_ok = labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && l.len() <= 63
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        })
        && labels.last().is_some_and(|tld| tld.len() >= 2);
    local_ok && domain_ok
}

/// Data do aviso: antes do fim do prazo da empresa e antes de a análise sumir.
pub(super) fn due_date(now: DateTime<Utc>, analysis_expires_at: DateTime<Utc>) -> DateTime<Utc> {
    let by_deadline = now + Duration::days(COMPANY_DEADLINE_DAYS);
    let by_retention = analysis_expires_at - Duration::days(SAFETY_MARGIN_DAYS);
    by_deadline.min(by_retention).max(now)
}

/// dd/mm/aaaa em horário de Brasília (UTC-3, sem horário de verão desde 2019).
fn br_date(t: DateTime<Utc>) -> String {
    let brt = FixedOffset::west_opt(3 * 3600).expect("offset válido");
    t.with_timezone(&brt).format("%d/%m/%Y").to_string()
}

fn new_token() -> String {
    // Dois UUID v4 (aleatórios) em hex: 244 bits, impossível de adivinhar.
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn unavailable() -> ApiError {
    ApiError::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "reminders_unavailable",
        "O lembrete por e-mail não está disponível agora",
    )
}

fn confirmation_message(to: &str, web_url: &str, token: &str, due_at: DateTime<Utc>) -> Message {
    Message {
        to: to.to_string(),
        subject: "Lembrete agendado no HumanoBill".into(),
        text: format!(
            "Olá!\n\nVamos te avisar em {} sobre o fim do prazo de resposta da empresa.\n\n\
             Para cancelar e apagar seu e-mail agora, abra este link:\n{web_url}/lembrete/cancelar/{token}\n\n\
             Depois do aviso, seu e-mail também é apagado dos nossos registros.\n",
            br_date(due_at)
        ),
    }
}

fn reminder_message(to: &str, web_url: &str, analysis_id: Uuid) -> Message {
    Message {
        to: to.to_string(),
        subject: "O prazo de resposta da empresa chegou ao fim".into(),
        text: format!(
            "Olá!\n\nVocê pediu este lembrete no HumanoBill. O prazo da empresa para responder \
             à sua contestação chegou ao fim.\n\n\
             Seu resultado: {web_url}/r/{analysis_id}\n\n\
             Próximos passos:\n\
             1. Veja se a empresa respondeu e se corrigiu a cobrança.\n\
             2. Se não respondeu, registre a reclamação na Anatel (telefone 1331) para telefone e \
             internet, ou na ANEEL (telefone 167) para energia.\n\
             3. Você também pode abrir o caso em consumidor.gov.br.\n\n\
             Seu e-mail já foi apagado dos nossos registros e não vamos escrever de novo.\n\n\
             Conteúdo informativo, não é orientação jurídica.\n"
        ),
    }
}

/// RF18: agenda o aviso. Exige consentimento próprio, separado do envio da fatura.
async fn create_reminder(
    State(s): State<ReminderState>,
    body: Result<Json<ReminderRequest>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let mailer = s.mailer.clone().ok_or_else(unavailable)?;
    let Json(body) = body.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Informe o e-mail e marque o consentimento",
        )
    })?;
    if !body.consent {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "consent_required",
            "Marque o consentimento para receber o lembrete",
        ));
    }
    if !valid_email(&body.email) {
        return Err(ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_email",
            "Informe um e-mail válido",
        ));
    }
    let id = Uuid::parse_str(&body.analysis_id).map_err(|_| ApiError::not_found())?;
    let stored = s.repo.get(id).await?.ok_or_else(ApiError::not_found)?;
    let now = Utc::now();
    if stored.expires_at <= now {
        return Err(ApiError::new(
            StatusCode::GONE,
            "expired",
            "Este resultado expirou. Analise de novo",
        ));
    }
    let due_at = due_date(now, stored.expires_at);
    let reminder = Reminder {
        token: new_token(),
        analysis_id: id,
        email: body.email.clone(),
        due_at,
    };
    s.repo.upsert_reminder(&reminder).await?;
    // O e-mail de confirmação leva o link de cancelamento e já prova que o
    // endereço recebe mensagens. Se falhar, desfaz tudo e apaga o e-mail.
    let confirm = confirmation_message(&body.email, &s.web_url, &reminder.token, due_at);
    if let Err(e) = mailer.send(&confirm).await {
        tracing::warn!(analysis_id = %id, error = %e, "lembrete: confirmação não enviada");
        s.repo.delete_reminder(&reminder.token).await?;
        return Err(ApiError::new(
            StatusCode::BAD_GATEWAY,
            "email_failed",
            "Não consegui enviar o e-mail agora. Confira o endereço e tente de novo",
        ));
    }
    tracing::info!(analysis_id = %id, due_at = %due_at.to_rfc3339(), "lembrete agendado");
    Ok((
        StatusCode::CREATED,
        Json(ReminderCreated {
            due_at: due_at.to_rfc3339(),
        }),
    ))
}

/// RF19: apaga o lembrete e o e-mail. Token inválido e já cancelado têm a mesma resposta.
async fn cancel_reminder(
    State(s): State<ReminderState>,
    Path(token): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if s.repo.delete_reminder(&token).await? {
        tracing::info!("lembrete cancelado");
        Ok(Json(
            json!({"message": "Lembrete cancelado e e-mail apagado"}),
        ))
    } else {
        Err(ApiError::new(
            StatusCode::NOT_FOUND,
            "not_found",
            "Este lembrete não existe ou já foi cancelado",
        ))
    }
}

/// Interna, chamada 1×/dia pelo GitHub Actions: envia os vencidos e apaga cada linha enviada.
async fn dispatch(
    State(s): State<ReminderState>,
    headers: HeaderMap,
) -> Result<impl IntoResponse, ApiError> {
    // Segredo vazio ou só com espaços = não configurado: nunca compara.
    let secret = s
        .cron_secret
        .as_deref()
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(unavailable)?;
    let sent_secret = headers
        .get("x-cron-secret")
        .map(|v| v.as_bytes())
        .unwrap_or_default();
    if !constant_time_eq(secret.as_bytes(), sent_secret) {
        return Err(ApiError::new(
            StatusCode::UNAUTHORIZED,
            "unauthorized",
            "Não autorizado",
        ));
    }
    let mailer = s.mailer.clone().ok_or_else(unavailable)?;
    let due = s.repo.due_reminders(Utc::now(), DISPATCH_BATCH).await?;
    let (mut sent, mut failed, mut dropped) = (0u32, 0u32, 0u32);
    for r in due {
        let msg = reminder_message(&r.email, &s.web_url, r.analysis_id);
        match mailer.send(&msg).await {
            Ok(()) => {
                // Apaga logo após enviar. Se a exclusão falhar, o próximo ciclo
                // reenvia: melhor repetir um aviso do que perder e guardar o e-mail.
                if let Err(e) = s.repo.delete_reminder(&r.token).await {
                    tracing::error!(analysis_id = %r.analysis_id, error = %e, "lembrete enviado, mas não apagado");
                }
                sent += 1;
            }
            // Recusa permanente (ex.: endereço inválido): repetir não adianta, então apaga
            // a linha e o e-mail agora, em vez de reter e tentar todo dia.
            Err(e) if e.is_permanent() => {
                if let Err(del) = s.repo.delete_reminder(&r.token).await {
                    tracing::error!(analysis_id = %r.analysis_id, error = %del, "lembrete recusado, mas não apagado");
                    failed += 1;
                } else {
                    tracing::warn!(analysis_id = %r.analysis_id, error = %e, "lembrete recusado e apagado");
                    dropped += 1;
                }
            }
            Err(e) => {
                // Falha transitória (rede, timeout, 408, 429, 5xx): mantém a linha
                // e tenta de novo na próxima rodada.
                tracing::warn!(analysis_id = %r.analysis_id, error = %e, "lembrete não enviado");
                failed += 1;
            }
        }
    }
    tracing::info!(sent, failed, dropped, "rotina de lembretes");
    Ok(Json(
        json!({"sent": sent, "failed": failed, "dropped": dropped}),
    ))
}

/// Compara sem encerrar cedo no primeiro byte diferente (evita ataque de tempo).
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

#[cfg(test)]
mod tests;
