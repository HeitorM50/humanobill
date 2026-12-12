//! Motor de regras: `ExtractedBill` + respostas do usuário -> achados.
//! Puro e determinístico: sem I/O, sem async, sem relógio, sem aleatoriedade (RNF11).
//! Catálogo de regras em docs/03-regras-negocio.md.
//!
//! Fluxo de `evaluate`:
//! 1. cada regra da tabela [`RULES`] que vale para o tipo de fatura devolve
//!    achados com a severidade **pretendida** e as perguntas que precisa;
//! 2. o motor completa `rule_id` e `legal_basis` a partir da tabela;
//! 3. o motor aplica o **cap central**: regra `Pending` ("a validar") nunca
//!    emite `indevido`, só `suspeito` (docs/03, princípio 5);
//! 4. achados e perguntas saem em ordem determinística.
//!
//! Quando a base legal de uma regra for conferida, basta trocar o `status`
//! dela em [`RULES`]: a severidade pretendida passa a aparecer sem mexer na regra.

mod bank;
mod card;
pub mod compare;
pub mod dispute;
mod energy;
pub mod legal;
mod shared;
mod telecom;
mod text;

use std::collections::BTreeMap;

use humanobill_core::{
    Answers, BillKind, Cents, ExtractedBill, Finding, Question, RuleStatus, Severity,
};

use legal::{
    ANEEL_BANDEIRAS, ANEEL_TARIFAS, CDC_6_III, CDC_30, CDC_39_III, CDC_42, CDC_52_P1,
    CMN_3919_CARTAO, CMN_3919_ESSENCIAIS, CMN_3919_PACOTE, CMN_3919_PREVIA, Legal, REN_173,
    REN_260_285, REN_283_289, REN_331_413, REN_343, REN_401_416, RGC_48, RGC_55_I, RGC_78_P1,
    RGC_83_84,
};

/// Versão do conjunto de regras, gravada em cada análise.
pub const RULES_VERSION: &str = "0.6.0";

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Evaluation {
    pub findings: Vec<Finding>,
    pub questions: Vec<Question>,
}

/// Achado como a regra o produz: severidade pretendida, sem `rule_id`,
/// sem base legal e sem o cap de status (o motor completa).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Draft {
    pub severity: Severity,
    pub title: String,
    pub explanation: String,
    pub item_refs: Vec<String>,
    pub original_text: Option<String>,
    pub page: Option<u32>,
    pub amount_cents: Cents,
}

/// Saída de uma regra.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Output {
    pub findings: Vec<Draft>,
    pub questions: Vec<Question>,
}

/// Entrada da tabela de regras (contrato `Rule` do docs/03).
#[derive(Debug, Clone, Copy)]
pub struct Rule {
    pub id: &'static str,
    /// Tipo de fatura em que a regra roda.
    pub kind: BillKind,
    /// `Pending` = "a validar": o motor rebaixa `indevido` para `suspeito`.
    pub status: RuleStatus,
    /// Base legal citada em todo achado da regra (vazia = só consistência).
    pub legal: &'static [Legal],
    eval: fn(&ExtractedBill, &Answers) -> Output,
}

impl Rule {
    /// Cópia da regra com outro status (para simular a validação em testes).
    pub fn with_status(self, status: RuleStatus) -> Rule {
        Rule { status, ..self }
    }
}

/// Tabela única de regras: id, status e base legal (docs/03).
/// Mudou o status ou a base legal de uma regra? Mude aqui e em `legal.rs`.
pub static RULES: &[Rule] = &[
    Rule {
        id: "TEL-01",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[CDC_39_III, RGC_48],
        eval: telecom::tel01,
    },
    Rule {
        id: "TEL-02",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[CDC_42],
        eval: telecom::tel02,
    },
    Rule {
        id: "TEL-03",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[RGC_78_P1],
        eval: telecom::tel03,
    },
    Rule {
        id: "TEL-04",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[RGC_78_P1],
        eval: telecom::tel04,
    },
    Rule {
        id: "TEL-05",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[CDC_30],
        eval: telecom::tel05,
    },
    Rule {
        id: "TEL-06",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[RGC_83_84],
        eval: telecom::tel06,
    },
    Rule {
        id: "TEL-07",
        kind: BillKind::Telecom,
        status: RuleStatus::Validated,
        legal: &[],
        eval: telecom::tel07,
    },
    Rule {
        id: "TEL-08",
        kind: BillKind::Telecom,
        // Base validada; a regra só emite `suspeito` por desenho ("clara" é subjetivo).
        status: RuleStatus::Validated,
        legal: &[CDC_6_III, RGC_55_I],
        eval: telecom::tel08,
    },
    Rule {
        id: "ENE-01",
        kind: BillKind::Energy,
        status: RuleStatus::Validated,
        legal: &[REN_343],
        eval: energy::ene01,
    },
    Rule {
        id: "ENE-02",
        kind: BillKind::Energy,
        // Procedimento validado; o limiar de 1,4x é heurística: só `suspeito`, por desenho.
        status: RuleStatus::Validated,
        legal: &[REN_401_416],
        eval: energy::ene02,
    },
    Rule {
        id: "ENE-03",
        kind: BillKind::Energy,
        // Base validada; só `suspeito`, por desenho (as exceções não aparecem na fatura).
        status: RuleStatus::Validated,
        legal: &[REN_283_289],
        eval: energy::ene03,
    },
    Rule {
        id: "ENE-04",
        kind: BillKind::Energy,
        // Base validada; só `suspeito`, por desenho (aviso de mudança de rota não aparece na fatura).
        status: RuleStatus::Validated,
        legal: &[REN_260_285],
        eval: energy::ene04,
    },
    Rule {
        id: "ENE-05",
        kind: BillKind::Energy,
        // Dados validados; a aplicação por ciclo (dois meses) segue "a validar".
        status: RuleStatus::Pending,
        legal: &[ANEEL_BANDEIRAS],
        eval: energy::ene05,
    },
    Rule {
        id: "ENE-06",
        kind: BillKind::Energy,
        // Base lida (art. 173), mas só numa cópia do texto compilado, e a comparação
        // depende do nome da distribuidora e da modalidade: "a validar", só `suspeito`.
        status: RuleStatus::Pending,
        legal: &[REN_173, ANEEL_TARIFAS],
        eval: energy::ene06,
    },
    Rule {
        id: "ENE-07",
        kind: BillKind::Energy,
        status: RuleStatus::Validated,
        legal: &[CDC_39_III, REN_331_413],
        eval: energy::ene07,
    },
    Rule {
        id: "ENE-08",
        kind: BillKind::Energy,
        status: RuleStatus::Validated,
        legal: &[],
        eval: energy::ene08,
    },
    Rule {
        id: "BAN-01",
        kind: BillKind::BankStatement,
        status: RuleStatus::Validated,
        legal: &[CMN_3919_PACOTE, CMN_3919_PREVIA, CDC_39_III],
        eval: bank::ban01,
    },
    Rule {
        id: "BAN-02",
        kind: BillKind::BankStatement,
        status: RuleStatus::Validated,
        legal: &[CMN_3919_ESSENCIAIS],
        eval: bank::ban02,
    },
    Rule {
        id: "BAN-03",
        kind: BillKind::BankStatement,
        status: RuleStatus::Validated,
        legal: &[CDC_39_III],
        eval: bank::ban03,
    },
    Rule {
        id: "CAR-01",
        kind: BillKind::CardBill,
        status: RuleStatus::Validated,
        legal: &[CDC_39_III, CMN_3919_PREVIA],
        eval: card::car01,
    },
    Rule {
        id: "CAR-02",
        kind: BillKind::CardBill,
        // Base lida (tarifas previstas para o cartão); a norma não diz "vedadas as demais"
        // com todas as letras e o nome da tarifa pode enganar: só `suspeito`, por desenho.
        status: RuleStatus::Validated,
        legal: &[CMN_3919_CARTAO],
        eval: card::car02,
    },
    Rule {
        id: "CAR-03",
        kind: BillKind::CardBill,
        // Igual à TEL-05: depende do que o usuário lembra da oferta, só `suspeito`.
        status: RuleStatus::Validated,
        legal: &[CDC_30],
        eval: card::car03,
    },
    Rule {
        id: "CAR-04",
        kind: BillKind::CardBill,
        status: RuleStatus::Validated,
        legal: &[CDC_52_P1],
        eval: card::car04,
    },
    Rule {
        id: "CAR-05",
        kind: BillKind::CardBill,
        status: RuleStatus::Validated,
        legal: &[],
        eval: card::car05,
    },
];

/// Status atual de uma regra, ou `None` se o id não existe.
pub fn status(rule_id: &str) -> Option<RuleStatus> {
    RULES.iter().find(|r| r.id == rule_id).map(|r| r.status)
}

/// Cap central (docs/03, princípio 5): regra a validar nunca emite `indevido`.
pub fn cap(severity: Severity, status: RuleStatus) -> Severity {
    match (status, severity) {
        (RuleStatus::Pending, Severity::Unlawful) => Severity::Suspicious,
        (_, s) => s,
    }
}

/// Avalia todas as regras da tabela [`RULES`] sobre a fatura.
pub fn evaluate(bill: &ExtractedBill, answers: &Answers) -> Evaluation {
    evaluate_with(RULES, bill, answers)
}

/// Igual a [`evaluate`], com uma tabela de regras explícita (útil em testes,
/// por exemplo para ver a severidade pretendida de uma regra já validada).
pub fn evaluate_with(rules: &[Rule], bill: &ExtractedBill, answers: &Answers) -> Evaluation {
    let mut findings = Vec::new();
    let mut questions = Vec::new();
    for rule in rules.iter().filter(|r| r.kind == bill.kind) {
        let out = (rule.eval)(bill, answers);
        questions.extend(out.questions);
        findings.extend(out.findings.into_iter().map(|d| Finding {
            id: finding_id(rule.id, &d.item_refs),
            rule_id: rule.id.to_owned(),
            severity: cap(d.severity, rule.status),
            title: d.title,
            explanation: d.explanation,
            item_refs: d.item_refs,
            original_text: d.original_text,
            page: d.page,
            amount_cents: d.amount_cents,
            legal_basis: rule.legal.iter().map(|l| l.to_ref()).collect(),
        }));
    }
    sort_findings(&mut findings);
    questions.sort_by(|a, b| a.id.cmp(&b.id));
    questions.dedup_by(|a, b| a.id == b.id);
    Evaluation {
        findings,
        questions,
    }
}

/// Id estável de um achado: "TEL-01:i2", "TEL-02:i1+i4" ou "TEL-07:-" (sem itens).
pub fn finding_id(rule_id: &str, item_refs: &[String]) -> String {
    if item_refs.is_empty() {
        format!("{rule_id}:-")
    } else {
        format!("{rule_id}:{}", item_refs.join("+"))
    }
}

/// Ordem: severidade (indevido, suspeito, ok), valor decrescente, regra, itens.
fn sort_findings(findings: &mut [Finding]) {
    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| b.amount_cents.cmp(&a.amount_cents))
            .then_with(|| a.rule_id.cmp(&b.rule_id))
            .then_with(|| a.item_refs.cmp(&b.item_refs))
            .then_with(|| a.title.cmp(&b.title))
    });
}

/// Total de um conjunto de achados sem contar duas vezes as mesmas cobranças.
///
/// Regras diferentes podem apontar as mesmas linhas da fatura, cada uma com a sua
/// estimativa do valor envolvido (na energia-1, ENE-02 e ENE-03 apontam o consumo, i1 e
/// i2). Somar as duas contestaria mais do que essas cobranças valem, e até mais que a
/// fatura inteira. Por isso os achados são agrupados pelo conjunto de `item_refs` e cada
/// grupo conta só o maior valor. Achado sem `item_refs` não se agrupa: conta sozinho.
/// A soma é saturada, como no resto do crate. O front espelha esta regra em
/// `apps/web/src/lib/findingsTotal.ts`.
pub fn deduped_total(findings: &[&Finding]) -> Cents {
    let mut groups: BTreeMap<Vec<&str>, Cents> = BTreeMap::new();
    let mut loose: Cents = 0;
    for f in findings {
        let mut key: Vec<&str> = f.item_refs.iter().map(String::as_str).collect();
        key.sort_unstable();
        key.dedup();
        if key.is_empty() {
            loose = loose.saturating_add(f.amount_cents);
        } else {
            groups
                .entry(key)
                .and_modify(|v| *v = (*v).max(f.amount_cents))
                .or_insert(f.amount_cents);
        }
    }
    groups.values().fold(loose, |acc, &v| acc.saturating_add(v))
}

/// Valor recuperável: total dos achados `indevido` (sem soma dupla, ver [`deduped_total`]);
/// em dobro se já pago (CDC art. 42).
pub fn recoverable_cents(findings: &[Finding], paid: Option<bool>) -> Cents {
    let unlawful: Vec<&Finding> = findings
        .iter()
        .filter(|f| f.severity == Severity::Unlawful)
        .collect();
    let base = deduped_total(&unlawful);
    if paid == Some(true) {
        base.saturating_mul(2)
    } else {
        base
    }
}

/// Construtores de fatura para testes.
#[cfg(test)]
pub(crate) mod testutil;

#[cfg(test)]
mod tests;
