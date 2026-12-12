//! Regras da fatura do cartão de crédito CAR-01 a CAR-05 (docs/03, seção Cartão).
//!
//! A fatura extraída traz as tarifas, serviços e encargos do emissor um a um; as
//! compras entram somadas num item só, sem nome de estabelecimento (prompt do
//! `crates/extract`). Cada função devolve a severidade **pretendida**; o
//! rebaixamento de regras "a validar" é feito pelo motor (`crate::cap`).

use humanobill_core::{
    Answer, Answers, BillItem, ExtractedBill, ItemCategory, Question, QuestionKind, Severity,
};

use crate::Output;
use crate::shared::{
    Asked, ask_per_item, draft, has_any_word, late_fee_items, pct_round, sum, sum_mismatch,
};
use crate::text::{brl, fold};

/// Folga de arredondamento no teto da multa (igual à TEL-03).
const ROUNDING_TOLERANCE_CENTS: i64 = 1;

/// Palavras de seguro ou serviço vendido junto com o cartão (CAR-01).
const SERVICE_KEYWORDS: &[&str] = &[
    "seguro",
    "protecao",
    "assistencia",
    "sms",
    "mensagem",
    "clube",
    "capitalizacao",
];

/// Trechos (sem acento, minúsculos) das tarifas previstas para o cartão de crédito
/// (Res. CMN 3.919/2010, art. 3º, V e Tabela I, item 5; art. 5º, XVIII e XIX).
const ALLOWED_FEE_MARKERS: &[&str] = &[
    "anuidade",
    "2a via",
    "2ª via",
    "segunda via",
    "saque",
    "retirada",
    "pagamento de conta",
    "pagamentocontas",
    "emerg",
    "plastico",
];

pub(crate) const Q_CAR03_ANNUAL_FEE: &str = "CAR-03:anuidade";

fn is_annual_fee(item: &BillItem) -> bool {
    item.amount_cents > 0 && has_any_word(item, &["anuidade"])
}

/// Seguro ou serviço cobrado (não a anuidade, nem encargo ou imposto).
fn is_service(item: &BillItem) -> bool {
    item.amount_cents > 0
        && !is_annual_fee(item)
        && match item.category {
            ItemCategory::ServicoAdicional => true,
            ItemCategory::Tarifa | ItemCategory::Outros | ItemCategory::Plano => {
                has_any_word(item, SERVICE_KEYWORDS)
            }
            _ => false,
        }
}

/// CAR-01: seguro ou serviço cobrado no cartão (seguro, proteção, SMS...).
/// Sem resposta: suspeito. "Não contratei": indevido (pretendido). "Contratei": ok.
pub(crate) fn car01(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    for item in bill.items.iter().filter(|i| is_service(i)) {
        let d = &item.description;
        ask_per_item(
            &mut out,
            item,
            answers,
            Asked {
                rule_id: "CAR-01",
                question: format!("Você contratou {d}?"),
                open: (
                    format!("Serviço extra no cartão: {d}"),
                    "Seguro ou serviço no cartão só pode ser cobrado se você pediu. Se não pediu, \
                     pode contestar e pedir o dinheiro de volta.",
                ),
                no: (
                    format!("Serviço não contratado: {d}"),
                    "Você disse que não contratou este serviço. Cobrança sem pedido não precisa \
                     ser paga e o valor pode ser devolvido.",
                ),
                yes: (
                    format!("Serviço confirmado: {d}"),
                    "Você confirmou que contratou este serviço. Nada a contestar aqui.",
                ),
            },
        );
    }
    out
}

/// CAR-02: tarifa fora da lista de tarifas do cartão de crédito. Sempre suspeito:
/// a norma lista o que pode, sem dizer "vedadas as demais", e o nome da tarifa
/// na fatura pode não deixar claro qual é.
pub(crate) fn car02(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let unexpected = bill.items.iter().filter(|i| {
        i.category == ItemCategory::Tarifa && i.amount_cents > 0 && !is_service(i) && {
            let text = fold(&format!("{} {}", i.description, i.original_text));
            !ALLOWED_FEE_MARKERS.iter().any(|m| text.contains(m))
        }
    });
    for item in unexpected {
        out.findings.push(draft(
            Severity::Suspicious,
            format!("Tarifa fora da lista do cartão: {}", item.description),
            "No cartão de crédito, as tarifas previstas são anuidade, 2ª via, saque, pagamento \
             de contas e avaliação emergencial de crédito."
                .into(),
            &[item],
            item.amount_cents,
        ));
    }
    out
}

/// CAR-03: anuidade cobrada em cartão oferecido sem anuidade (a oferta vincula).
/// Sem resposta: só a pergunta. "Foi oferecido sem anuidade": suspeito. "Não": ok.
pub(crate) fn car03(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    let fees: Vec<&BillItem> = bill.items.iter().filter(|i| is_annual_fee(i)).collect();
    if fees.is_empty() {
        return out;
    }
    out.questions.push(Question {
        id: Q_CAR03_ANNUAL_FEE.into(),
        rule_id: "CAR-03".into(),
        item_id: None,
        text: "O cartão foi oferecido a você sem anuidade?".into(),
        kind: QuestionKind::YesNo,
    });
    let finding = match answers.get(Q_CAR03_ANNUAL_FEE) {
        Some(Answer::Yes) => draft(
            Severity::Suspicious,
            "Anuidade em cartão oferecido sem anuidade".into(),
            "Você disse que o cartão veio sem anuidade. A oferta deve ser cumprida: guarde \
             o anúncio ou a mensagem da oferta."
                .into(),
            &fees,
            sum(&fees),
        ),
        Some(Answer::No) => draft(
            Severity::Ok,
            "Anuidade prevista na oferta".into(),
            "Você disse que o cartão não foi oferecido sem anuidade. Nada a contestar aqui.".into(),
            &fees,
            sum(&fees),
        ),
        _ => return out,
    };
    out.findings.push(finding);
    out
}

/// CAR-04: multa por atraso acima de 2% do valor em atraso (CDC art. 52, § 1º).
pub(crate) fn car04(bill: &ExtractedBill, _answers: &Answers) -> Output {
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
                "A multa foi {}, mais que 2% do valor em atraso ({}). No cartão, o limite da \
                 multa é 2%.",
                brl(fees.fine_cents),
                brl(allowed)
            ),
            &late_fee_items(bill, &["multa"]),
            fees.fine_cents - allowed,
        ));
    }
    out
}

/// CAR-05: soma dos itens diferente do total (igual à TEL-07).
pub(crate) fn car05(bill: &ExtractedBill, _answers: &Answers) -> Output {
    sum_mismatch(bill)
}

#[cfg(test)]
mod tests;
