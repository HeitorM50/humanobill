//! Regras de telecom TEL-01 a TEL-08 (docs/03, seção Telecom).
//!
//! Cada função devolve a severidade **pretendida** pela regra. O rebaixamento
//! de regras "a validar" é feito pelo motor (`crate::cap`), não aqui.

//!
//! Arredondamento: limites percentuais são calculados em centavos inteiros com
//! arredondamento "meio para cima" (`(x + d/2) / d`), e só acusamos quando o
//! valor cobrado passa do limite por mais de [`ROUNDING_TOLERANCE_CENTS`].

use std::collections::BTreeMap;

use chrono::{Datelike, NaiveDate};
use humanobill_core::{
    Answer, Answers, BillItem, Cents, ExtractedBill, ItemCategory, Question, QuestionKind, Severity,
};

use crate::Output;
use crate::shared::{dias, draft, late_fee_items, parse_month, pct_round, sum, sum_mismatch};
use crate::text::{brl, has_word, normalized, tokens};

/// Folga para arredondamentos nos limites de multa, juros e plano.
pub(crate) const ROUNDING_TOLERANCE_CENTS: Cents = 1;

/// Palavras (radicais no singular, sem acento) que indicam serviço adicional (TEL-01).
const SVA_KEYWORDS: &[&str] = &[
    "seguro",
    "clube",
    "conteudo",
    "banca",
    "musica",
    "jogo",
    "antivirus",
    "backup",
    "cloud",
    "assistencia",
    "protecao",
];

/// Palavras que, sozinhas, não dizem o que é a cobrança (TEL-08).
const GENERIC_WORDS: &[&str] = &["outro", "outra", "diverso", "diversa", "servico", "ajuste"];

/// Palavras de ligação ignoradas na TEL-08.
const STOPWORDS: &[&str] = &["de", "da", "do", "das", "dos", "e"];

pub(crate) const Q_TEL05_PLAN: &str = "TEL-05:plano";
pub(crate) const Q_TEL06_CANCEL: &str = "TEL-06:cancelamento";

fn q_tel01(item_id: &str) -> String {
    format!("TEL-01:{item_id}")
}

/// TEL-01: serviço adicional (SVA). Sem resposta: suspeito. "Não contratei":
/// indevido (pretendido). "Contratei": ok.
pub(crate) fn tel01(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    for item in bill.items.iter().filter(|i| is_sva(i)) {
        let qid = q_tel01(&item.id);
        out.questions.push(Question {
            id: qid.clone(),
            rule_id: "TEL-01".into(),
            item_id: Some(item.id.clone()),
            text: format!("Você contratou {}?", item.description),
            kind: QuestionKind::YesNo,
        });
        let (severity, title, explanation) = match answers.get(&qid) {
            Some(Answer::No) => (
                Severity::Unlawful,
                format!("Serviço não contratado: {}", item.description),
                "Você disse que não contratou este serviço. Cobrança sem pedido pode ser \
                 contestada e o valor, devolvido."
                    .to_owned(),
            ),
            Some(Answer::Yes) => (
                Severity::Ok,
                format!("Serviço confirmado: {}", item.description),
                "Você confirmou que contratou este serviço. Nada a contestar aqui.".to_owned(),
            ),
            _ => (
                Severity::Suspicious,
                format!("Serviço extra: {}", item.description),
                "Serviço cobrado à parte do plano. Se você não pediu, pode contestar e pedir \
                 o dinheiro de volta."
                    .to_owned(),
            ),
        };
        out.findings.push(draft(
            severity,
            title,
            explanation,
            &[item],
            item.amount_cents,
        ));
    }
    out
}

fn is_sva(item: &BillItem) -> bool {
    match item.category {
        ItemCategory::Plano | ItemCategory::Imposto | ItemCategory::EncargoAtraso => false,
        ItemCategory::ServicoAdicional => true,
        _ => {
            let t = tokens(&item.description);
            SVA_KEYWORDS.iter().any(|k| has_word(&t, k))
        }
    }
}

/// TEL-02: itens com mesma descrição normalizada, mesmo valor e mesmo período.
pub(crate) fn tel02(bill: &ExtractedBill, _answers: &Answers) -> Output {
    type Key = (String, Cents, Option<(NaiveDate, NaiveDate)>);
    let mut groups: BTreeMap<Key, Vec<&BillItem>> = BTreeMap::new();
    // Itens sem valor positivo (descontos, zerados) não geram cobrança em dobro.
    for item in bill.items.iter().filter(|i| i.amount_cents > 0) {
        let period = item.period.as_ref().map(|p| (p.start, p.end));
        groups
            .entry((normalized(&item.description), item.amount_cents, period))
            .or_default()
            .push(item);
    }
    let mut out = Output::default();
    for ((_, amount, _), items) in groups.into_iter().filter(|(_, v)| v.len() > 1) {
        let n = items.len();
        let extra = Cents::try_from(n - 1).unwrap_or(Cents::MAX);
        out.findings.push(draft(
            Severity::Suspicious,
            format!("Cobrança repetida: {}", items[0].description),
            format!(
                "Este item aparece {n} vezes com o mesmo valor. Confira se não foi cobrado \
                 mais de uma vez."
            ),
            &items,
            amount.saturating_mul(extra),
        ));
    }
    out
}

/// TEL-03: multa por atraso acima de 2% do valor em atraso.
pub(crate) fn tel03(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(fees) = bill.late_fees.as_ref().filter(|f| f.base_cents > 0) else {
        return out;
    };
    let allowed = pct_round(fees.base_cents, 2, 100);
    if fees.fine_cents > allowed.saturating_add(ROUNDING_TOLERANCE_CENTS) {
        out.findings.push(draft(
            Severity::Unlawful,
            "Multa por atraso acima de 2%".into(),
            format!(
                "A multa foi {}, mais que 2% do valor em atraso ({}). Acima de 2% pode ser \
                 abusivo.",
                brl(fees.fine_cents),
                brl(allowed)
            ),
            &late_fee_items(bill, &["multa"]),
            fees.fine_cents - allowed,
        ));
    }
    out
}

/// TEL-04: juros de mora acima de 1% ao mês, pro rata dia (1%/30 por dia).
pub(crate) fn tel04(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(fees) = bill.late_fees.as_ref().filter(|f| f.base_cents > 0) else {
        return out;
    };
    let days = Cents::from(fees.days_late);
    let allowed = pct_round(fees.base_cents, days, 3_000);
    if fees.interest_cents > allowed.saturating_add(ROUNDING_TOLERANCE_CENTS) {
        let dias = dias(days);
        out.findings.push(draft(
            Severity::Unlawful,
            "Juros de atraso acima de 1% ao mês".into(),
            format!(
                "Os juros foram {}. Para {dias} de atraso, 1% ao mês daria no máximo {}.",
                brl(fees.interest_cents),
                brl(allowed)
            ),
            &late_fee_items(bill, &["juro", "mora"]),
            fees.interest_cents - allowed,
        ));
    }
    out
}

/// TEL-05: soma dos itens de plano acima do valor do plano informado.
pub(crate) fn tel05(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    let plans: Vec<&BillItem> = bill
        .items
        .iter()
        .filter(|i| i.category == ItemCategory::Plano)
        .collect();
    if plans.is_empty() {
        return out;
    }
    out.questions.push(Question {
        id: Q_TEL05_PLAN.into(),
        rule_id: "TEL-05".into(),
        item_id: None,
        text: "Quanto custa o seu plano contratado?".into(),
        kind: QuestionKind::Amount,
    });
    let Some(&Answer::Amount(price)) = answers.get(Q_TEL05_PLAN) else {
        return out;
    };
    if price < 0 {
        return out;
    }
    let charged = sum(&plans);
    let finding = if charged > price.saturating_add(ROUNDING_TOLERANCE_CENTS) {
        draft(
            Severity::Suspicious,
            "Mensalidade acima do plano".into(),
            format!(
                "A mensalidade cobrada é {}, mas você disse que o plano custa {}. A oferta deve \
                 ser cumprida.",
                brl(charged),
                brl(price)
            ),
            &plans,
            charged - price,
        )
    } else {
        draft(
            Severity::Ok,
            "Mensalidade confere com o plano".into(),
            "A mensalidade cobrada bate com o valor do plano que você informou.".into(),
            &plans,
            0,
        )
    };
    out.findings.push(finding);
    out
}

/// TEL-06: mês de referência posterior ao mês do cancelamento informado.
pub(crate) fn tel06(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(&Answer::Date(cancel)) = answers.get(Q_TEL06_CANCEL) else {
        return out;
    };
    let Some((year, month)) = parse_month(&bill.reference_month) else {
        return out;
    };
    if (year, month) <= (cancel.year(), cancel.month()) {
        return out;
    }
    let charged: Vec<&BillItem> = bill
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.category,
                ItemCategory::Plano | ItemCategory::ServicoAdicional
            )
        })
        .collect();
    if charged.is_empty() {
        return out;
    }
    out.findings.push(draft(
        Severity::Unlawful,
        "Cobrança depois do cancelamento".into(),
        format!(
            "Esta fatura é de {month:02}/{year}, depois do cancelamento que você informou. \
             Plano e serviços não deveriam ser cobrados."
        ),
        &charged,
        sum(&charged),
    ));
    out
}

/// TEL-07: soma dos itens diferente do total, além da tolerância do core.
pub(crate) fn tel07(bill: &ExtractedBill, _answers: &Answers) -> Output {
    sum_mismatch(bill)
}

/// TEL-08: descrição genérica ("outros", "serviços diversos", "ajuste") ou só código.
pub(crate) fn tel08(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    for item in bill.items.iter().filter(|i| is_generic(&i.description)) {
        let title = if normalized(&item.description).is_empty() {
            "Item sem descrição clara".to_owned()
        } else {
            format!("Item sem descrição clara: {}", item.description.trim())
        };
        out.findings.push(draft(
            Severity::Suspicious,
            title,
            "Não dá para saber o que é esta cobrança. A empresa deve explicar cada item com \
             clareza."
                .into(),
            &[item],
            item.amount_cents,
        ));
    }
    out
}

/// Genérica = toda palavra é genérica, de ligação ou código (tem dígito).
/// Descrição vazia ou só com símbolos também conta.
fn is_generic(description: &str) -> bool {
    tokens(description).iter().all(|t| {
        let one = std::slice::from_ref(t);
        STOPWORDS.contains(&t.as_str())
            || t.chars().any(|c| c.is_ascii_digit())
            || GENERIC_WORDS.iter().any(|g| has_word(one, g))
    })
}

#[cfg(test)]
mod tests;
