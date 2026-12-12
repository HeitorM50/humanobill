//! Regras do extrato de conta corrente BAN-01 a BAN-03 (docs/03, seção Banco).
//!
//! O extrato extraído só traz o que o banco cobrou no período (tarifas, pacote,
//! seguros e outros produtos): as movimentações da pessoa não são extraídas
//! (prompt do `crates/extract`). Cada função devolve a severidade **pretendida**;
//! o rebaixamento de regras "a validar" é feito pelo motor (`crate::cap`).
//!
//! Cada item cai em no máximo uma regra, nesta ordem: pacote (BAN-01), produto
//! (BAN-03) e tarifa de serviço essencial (BAN-02).

use humanobill_core::{
    Answer, Answers, BillItem, ExtractedBill, ItemCategory, Question, QuestionKind, Severity,
};

use crate::Output;
use crate::shared::{Asked, ask_per_item, draft, has_any_word};
use crate::text::fold;

/// Palavras de pacote ou cesta de serviços (BAN-01).
const PACKAGE_KEYWORDS: &[&str] = &["pacote", "cesta"];

/// Palavras de produto que o banco vende e debita na conta (BAN-03).
const PRODUCT_KEYWORDS: &[&str] = &[
    "seguro",
    "capitalizacao",
    "clube",
    "assistencia",
    "protecao",
];

/// Canal presencial: por opção do cliente, pode ser cobrado desde o primeiro
/// evento (Res. CMN 3.919, art. 2º, § 1º, I). Inclui as siglas da Tabela I
/// ("SAQUEpessoal", "EXTRATOmês(P)").
const IN_PERSON_MARKERS: &[&str] = &["pessoal", "guiche", "presencial", "(p)"];

/// Saque em rede de outra empresa: a norma fala só em "terminal de
/// autoatendimento", sem ressalva. Sem fonte oficial, fica no máximo suspeito.
const SHARED_NETWORK_WORDS: &[&str] = &["rede", "24h", "24horas", "banco24horas"];

fn is_shared_network(item: &BillItem) -> bool {
    has_any_word(item, SHARED_NETWORK_WORDS) || folded(item).contains("24 horas")
}

/// Serviço essencial com cota grátis por mês (Res. CMN 3.919, art. 2º, I).
struct Essential {
    /// Sufixo do id da pergunta ("BAN-02:saque").
    key: &'static str,
    /// Trechos (sem acento, minúsculos) que identificam o serviço na descrição.
    markers: &'static [&'static str],
    question: &'static str,
    /// Explicação sem resposta.
    open: &'static str,
    /// Explicação quando a pessoa não passou da cota.
    free: &'static str,
    /// Explicação quando a pessoa passou da cota.
    paid: &'static str,
}

const ESSENTIALS: &[Essential] = &[
    Essential {
        key: "extrato",
        markers: &["extrato"],
        question: "Neste mês, você pediu mais de 2 extratos?",
        open: "Até 2 extratos por mês são grátis. Se você não passou disso, esta tarifa não \
               deveria ser cobrada.",
        free: "Você não passou de 2 extratos no mês. Eles são grátis pela regra dos serviços \
               essenciais da conta.",
        paid: "Você passou de 2 extratos no mês. A partir do terceiro, o banco pode cobrar.",
    },
    Essential {
        key: "cheque",
        markers: &["folha", "talao", "talonario"],
        question: "Neste mês, você pediu mais de 10 folhas de cheque?",
        open: "Até 10 folhas de cheque por mês são grátis. Se você não passou disso, esta \
               tarifa não deveria ser cobrada.",
        free: "Você não passou de 10 folhas de cheque no mês. Elas são grátis pela regra dos \
               serviços essenciais da conta.",
        paid: "Você passou de 10 folhas de cheque no mês. A partir daí, o banco pode cobrar.",
    },
    Essential {
        key: "saque",
        markers: &["saque"],
        question: "Neste mês, você fez mais de 4 saques nos caixas eletrônicos do banco?",
        open: "Até 4 saques por mês nos caixas eletrônicos são grátis. Se você não passou \
               disso, esta tarifa não deveria ser cobrada.",
        free: "Você não passou de 4 saques no mês. Eles são grátis pela regra dos serviços \
               essenciais da conta.",
        paid: "Você passou de 4 saques no mês. A partir do quinto, o banco pode cobrar.",
    },
];

/// Texto do item (descrição + trecho original) sem acento e em minúsculas.
fn folded(item: &BillItem) -> String {
    fold(&format!("{} {}", item.description, item.original_text))
}

/// Itens que o banco cobra e que as regras podem acusar: valor positivo e
/// categoria de cobrança (impostos e encargos de limite ficam de fora).
fn is_charge(item: &BillItem) -> bool {
    item.amount_cents > 0
        && matches!(
            item.category,
            ItemCategory::Tarifa
                | ItemCategory::ServicoAdicional
                | ItemCategory::Plano
                | ItemCategory::Outros
        )
}

fn is_package(item: &BillItem) -> bool {
    is_charge(item)
        && item.category != ItemCategory::ServicoAdicional
        && has_any_word(item, PACKAGE_KEYWORDS)
}

fn is_product(item: &BillItem) -> bool {
    is_charge(item)
        && !is_package(item)
        && (item.category == ItemCategory::ServicoAdicional || has_any_word(item, PRODUCT_KEYWORDS))
}

/// Serviço essencial cobrado por este item (tarifa avulsa, fora do canal presencial).
fn essential_of(item: &BillItem) -> Option<&'static Essential> {
    if !is_charge(item) || is_package(item) || is_product(item) {
        return None;
    }
    let text = folded(item);
    if IN_PERSON_MARKERS.iter().any(|m| text.contains(m)) {
        return None;
    }
    ESSENTIALS
        .iter()
        .find(|e| e.markers.iter().any(|m| text.contains(m)))
}

/// BAN-01: pacote ou cesta de serviços cobrado. Sem resposta: suspeito.
/// "Não contratei": indevido (pretendido). "Contratei": ok.
pub(crate) fn ban01(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    for item in bill.items.iter().filter(|i| is_package(i)) {
        let d = &item.description;
        ask_per_item(
            &mut out,
            item,
            answers,
            Asked {
                rule_id: "BAN-01",
                question: format!("Você assinou contrato para {d}?"),
                open: (
                    format!("Pacote de tarifas: {d}"),
                    "O banco só cobra pacote com contrato. Sem pacote, você paga só o que usar, \
                     e os serviços essenciais são grátis.",
                ),
                no: (
                    format!("Pacote não contratado: {d}"),
                    "Você disse que não contratou este pacote. Cobrança sem contrato pode ser \
                     contestada e o valor, devolvido.",
                ),
                yes: (
                    format!("Pacote confirmado: {d}"),
                    "Você confirmou que contratou este pacote. Nada a contestar aqui.",
                ),
            },
        );
    }
    out
}

/// BAN-02: tarifa de serviço essencial com cota grátis no mês (extrato, folhas de
/// cheque, saque). Uma pergunta por serviço; um achado por item.
/// "Não passei da cota": indevido (pretendido). "Passei": ok. Saque em rede de
/// outra empresa fica no máximo suspeito.
pub(crate) fn ban02(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    for e in ESSENTIALS {
        let items: Vec<&BillItem> = bill
            .items
            .iter()
            .filter(|i| essential_of(i).is_some_and(|x| x.key == e.key))
            .collect();
        if items.is_empty() {
            continue;
        }
        let qid = format!("BAN-02:{}", e.key);
        out.questions.push(Question {
            id: qid.clone(),
            rule_id: "BAN-02".into(),
            item_id: None,
            text: e.question.into(),
            kind: QuestionKind::YesNo,
        });
        let answer = answers.get(&qid);
        for item in items {
            let d = &item.description;
            let shared = e.key == "saque" && is_shared_network(item);
            let (severity, title, explanation) = match answer {
                Some(Answer::Yes) => (
                    Severity::Ok,
                    format!("Tarifa acima da cota grátis: {d}"),
                    e.paid,
                ),
                Some(Answer::No) if shared => (
                    Severity::Suspicious,
                    format!("Tarifa de saque em outra rede: {d}"),
                    "Saque em caixa eletrônico de outra rede pode ter regra diferente. Pergunte \
                     ao banco se este saque entra na cota grátis.",
                ),
                Some(Answer::No) => (
                    Severity::Unlawful,
                    format!("Tarifa de serviço grátis: {d}"),
                    e.free,
                ),
                _ => (
                    Severity::Suspicious,
                    format!("Tarifa que pode ser grátis: {d}"),
                    e.open,
                ),
            };
            out.findings.push(draft(
                severity,
                title,
                explanation.to_owned(),
                &[item],
                item.amount_cents,
            ));
        }
    }
    out
}

/// BAN-03: seguro, título de capitalização ou outro produto debitado na conta.
/// Sem resposta: suspeito. "Não contratei": indevido (pretendido). "Contratei": ok.
pub(crate) fn ban03(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    for item in bill.items.iter().filter(|i| is_product(i)) {
        let d = &item.description;
        ask_per_item(
            &mut out,
            item,
            answers,
            Asked {
                rule_id: "BAN-03",
                question: format!("Você contratou {d}?"),
                open: (
                    format!("Produto debitado na conta: {d}"),
                    "Seguro ou outro produto só pode ser cobrado se você pediu. Se não pediu, \
                     pode contestar e pedir o dinheiro de volta.",
                ),
                no: (
                    format!("Produto não contratado: {d}"),
                    "Você disse que não contratou este produto. Cobrança sem pedido não precisa \
                     ser paga e o valor pode ser devolvido.",
                ),
                yes: (
                    format!("Produto confirmado: {d}"),
                    "Você confirmou que contratou este produto. Nada a contestar aqui.",
                ),
            },
        );
    }
    out
}

#[cfg(test)]
mod tests;
