//! #62: painel coletivo anonimizado (`GET /stats`). Só lê, sem IA e sem escrita.
//!
//! Privacidade: conta só análises enviadas (`source = 'upload'`) e não expiradas.
//! Devolve apenas contagens por tipo de fatura e por regra: sem empresa, sem valor,
//! sem ids. K-anonimato: grupo com menos de `STATS_MIN_GROUP` análises não aparece.

use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Json,
    extract::State,
    http::{HeaderValue, header},
    response::IntoResponse,
    routing::{MethodRouter, get},
};
use chrono::Utc;
use humanobill_core::{BillKind, KindStats, RuleStats, STATS_MIN_GROUP, Stats};

use crate::{
    error::ApiError,
    repo::{Repo, StatsCounts},
};

/// Por quanto tempo o resultado fica em memória antes de consultar o banco de novo.
const CACHE_TTL: Duration = Duration::from_secs(5 * 60);

/// Último resultado calculado e o instante em que foi guardado.
type Cache = Mutex<Option<(Instant, Arc<Stats>)>>;

/// Estado só desta rota: o repositório e o cache (um por `router`, não global).
#[derive(Clone)]
struct StatsState {
    repo: Arc<dyn Repo>,
    cache: Arc<Cache>,
}

/// Rota `GET /stats`, com cache em memória de alguns minutos.
pub(super) fn route<S: Clone + Send + Sync + 'static>(repo: Arc<dyn Repo>) -> MethodRouter<S> {
    get(get_stats).with_state(StatsState {
        repo,
        cache: Arc::new(Mutex::new(None)),
    })
}

async fn get_stats(State(s): State<StatsState>) -> Result<impl IntoResponse, ApiError> {
    let cached = s
        .cache
        .lock()
        .expect("lock")
        .as_ref()
        .filter(|(at, _)| at.elapsed() < CACHE_TTL)
        .map(|(_, stats)| stats.clone());
    let stats = match cached {
        Some(stats) => stats,
        None => {
            let counts = s.repo.stats_counts(Utc::now()).await?;
            let stats = Arc::new(build_stats(counts));
            *s.cache.lock().expect("lock") = Some((Instant::now(), stats.clone()));
            stats
        }
    };
    Ok((
        [(
            header::CACHE_CONTROL,
            HeaderValue::from_static("public, max-age=60"),
        )],
        Json((*stats).clone()),
    ))
}

/// Título curto de cada regra, em português claro. Um teste confere que todas as
/// regras do motor têm título; o `crates/rules` fica intocado.
fn short_title(rule_id: &str) -> Option<&'static str> {
    Some(match rule_id {
        "TEL-01" => "Serviço extra que você não pediu",
        "TEL-02" => "Cobrança repetida",
        "TEL-03" => "Multa de atraso acima de 2%",
        "TEL-04" => "Juros de atraso acima de 1% ao mês",
        "TEL-05" => "Mensalidade acima do plano",
        "TEL-06" => "Cobrança depois do cancelamento",
        "TEL-07" => "Soma dos itens não bate com o total",
        "TEL-08" => "Item sem descrição clara",
        "ENE-01" => "Multa ou juros de atraso acima do limite",
        "ENE-02" => "Consumo muito acima do seu normal",
        "ENE-03" => "Leitura estimada, não medida",
        "ENE-04" => "Dias de faturamento fora do padrão",
        "ENE-05" => "Bandeira tarifária diferente da vigente",
        "ENE-06" => "Tarifa acima da homologada pela ANEEL",
        "ENE-07" => "Seguro ou doação na conta de luz",
        "ENE-08" => "Soma dos itens não bate com o total",
        "BAN-01" => "Pacote de tarifas sem contrato",
        "BAN-02" => "Tarifa de serviço que é grátis",
        "BAN-03" => "Seguro ou produto debitado na conta",
        "CAR-01" => "Seguro ou serviço extra no cartão",
        "CAR-02" => "Tarifa fora da lista do cartão",
        "CAR-03" => "Anuidade em cartão sem anuidade",
        "CAR-04" => "Multa de atraso acima de 2%",
        "CAR-05" => "Soma dos itens não bate com o total",
        _ => return None,
    })
}

/// Aplica o k-anonimato e calcula os percentuais. Função pura (sem banco, sem relógio).
pub(super) fn build_stats(counts: StatsCounts) -> Stats {
    let total_of = |kind: BillKind| {
        counts
            .kinds
            .iter()
            .filter(|(k, _)| *k == kind)
            .map(|(_, n)| *n)
            .sum::<u32>()
    };

    let kinds = [
        BillKind::Telecom,
        BillKind::Energy,
        BillKind::BankStatement,
        BillKind::CardBill,
    ]
    .into_iter()
    .map(|kind| {
        let total = total_of(kind);
        KindStats {
            kind,
            total: (total >= STATS_MIN_GROUP).then_some(total),
            has_hidden_findings: counts
                .rules
                .iter()
                .any(|r| r.kind == kind && r.count < STATS_MIN_GROUP),
        }
    })
    .collect();

    let mut rules: Vec<RuleStats> = counts
        .rules
        .iter()
        .filter(|r| r.count >= STATS_MIN_GROUP)
        .filter_map(|r| {
            let total = total_of(r.kind);
            // Sem total do tipo (ou total menor que o achado) o dado é inconsistente: não mostra.
            if total < STATS_MIN_GROUP || r.count > total {
                return None;
            }
            let percent = (u64::from(r.count) * 100 + u64::from(total) / 2) / u64::from(total);
            Some(RuleStats {
                rule_id: r.rule_id.clone(),
                title: short_title(&r.rule_id)
                    .unwrap_or(r.rule_id.as_str())
                    .to_string(),
                kind: r.kind,
                severity: r.severity,
                count: r.count,
                percent: u8::try_from(percent).unwrap_or(100),
            })
        })
        .collect();
    rules.sort_by(|a, b| {
        b.count
            .cmp(&a.count)
            .then_with(|| a.rule_id.cmp(&b.rule_id))
            .then_with(|| a.severity.cmp(&b.severity))
    });

    Stats {
        min_group: STATS_MIN_GROUP,
        kinds,
        rules,
    }
}

#[cfg(test)]
mod tests;
