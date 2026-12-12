//! RF16: comparar duas análises já existentes (docs/04). Só lê: sem IA, sem escrita.

use axum::{
    Json,
    extract::{State, rejection::JsonRejection},
    http::StatusCode,
    response::IntoResponse,
};
use chrono::Utc;
use humanobill_core::ExtractedBill;
use humanobill_rules::compare::{CompareError, compare};
use serde::Deserialize;
use uuid::Uuid;

use super::AppState;
use crate::error::ApiError;

/// Corpo do `POST /comparisons`: exatamente dois ids de análise.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CompareBody {
    analysis_ids: [String; 2],
}

/// Lê a fatura de uma análise: 404 se não existe, 410 se já expirou (RF14).
async fn load_bill(s: &AppState, id: &str) -> Result<ExtractedBill, ApiError> {
    let id = Uuid::parse_str(id).map_err(|_| ApiError::not_found())?;
    let stored = s.repo.get(id).await?.ok_or_else(ApiError::not_found)?;
    if stored.expires_at <= Utc::now() {
        return Err(ApiError::new(
            StatusCode::GONE,
            "expired",
            "Este resultado expirou. Analise de novo",
        ));
    }
    Ok(stored.analysis.bill)
}

/// RF16: diferença entre duas faturas da mesma operadora (cálculo puro, sem IA).
pub(super) async fn create_comparison(
    State(s): State<AppState>,
    body: Result<Json<CompareBody>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let Json(body) = body.map_err(|_| {
        ApiError::new(
            StatusCode::BAD_REQUEST,
            "invalid_body",
            "Envie os ids de duas análises",
        )
    })?;
    let [first, second] = &body.analysis_ids;
    let a = load_bill(&s, first).await?;
    let b = load_bill(&s, second).await?;
    let comparison = compare(&a, &b).map_err(|e| match e {
        CompareError::DifferentProvider => ApiError::new(
            StatusCode::BAD_REQUEST,
            "different_provider",
            "Compare faturas da mesma operadora",
        ),
        CompareError::SameMonth => ApiError::new(
            StatusCode::BAD_REQUEST,
            "same_month",
            "Envie faturas de meses diferentes",
        ),
    })?;
    // Log sem conteúdo da fatura: só contagens.
    tracing::info!(
        added = comparison.added.len(),
        removed = comparison.removed.len(),
        changed = comparison.changed.len(),
        "comparação feita"
    );
    Ok(Json(comparison))
}

#[cfg(test)]
mod tests;
