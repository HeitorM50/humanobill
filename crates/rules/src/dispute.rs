//! Contestação pronta (RF11) e roteiro "Onde reclamar" (RF12).
//!
//! Gerado por template determinístico, sem IA: o texto sempre cita o item,
//! o valor, o mês de referência e a base legal dos achados selecionados.

use humanobill_core::{
    BillKind, Cents, Dispute, DisputeCallStep, DisputeStep, ExtractedBill, Finding, Severity,
};

use crate::deduped_total;
use crate::text::brl;

pub const DISCLAIMER: &str = "Conteúdo informativo, não é orientação jurídica.";

/// Erros de seleção da contestação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisputeError {
    /// Nenhum achado selecionado.
    Empty,
    /// Achado `ok` não pode ser contestado.
    NotDisputable(String),
}

/// Gera a contestação a partir dos achados selecionados (já resolvidos pelo chamador).
pub fn build(
    bill: &ExtractedBill,
    selected: &[&Finding],
    paid: Option<bool>,
    protocol: Option<&str>,
) -> Result<Dispute, DisputeError> {
    if selected.is_empty() {
        return Err(DisputeError::Empty);
    }
    if let Some(f) = selected.iter().find(|f| f.severity == Severity::Ok) {
        return Err(DisputeError::NotDisputable(f.id.clone()));
    }

    // Sem soma dupla: achados sobre as mesmas cobranças contam uma vez (`deduped_total`).
    // Soma saturada: valores absurdos vindos de fora não podem dar panic (debug) nem
    // enrolar (release). Mesma política do `saturating_mul(2)` do dobro abaixo.
    let total_cents = deduped_total(selected);
    let plain_sum: Cents = selected
        .iter()
        .fold(0, |acc: Cents, f| acc.saturating_add(f.amount_cents));
    let month = month_pt(&bill.reference_month);
    let due = bill.due_date.format("%d/%m/%Y");

    let mut t = String::new();
    t.push_str(&match bill.kind {
        // O extrato não vence: cita o fim do período.
        BillKind::BankStatement => format!(
            "Olá. Sou cliente de {} e contesto cobranças do extrato da minha conta corrente de {} (período até {}).\n\n",
            bill.provider_name, month, due
        ),
        BillKind::CardBill => format!(
            "Olá. Sou cliente de {} e contesto cobranças da fatura do cartão de {} (vencimento em {}).\n\n",
            bill.provider_name, month, due
        ),
        BillKind::Telecom | BillKind::Energy => format!(
            "Olá. Sou cliente da {} e contesto cobranças da fatura de {} (vencimento em {}).\n\n",
            bill.provider_name, month, due
        ),
    });
    t.push_str("Itens contestados:\n");
    for f in selected {
        let item = item_label(bill, f);
        let bases: Vec<&str> = f.legal_basis.iter().map(|l| l.label.as_str()).collect();
        let base = if bases.is_empty() {
            String::new()
        } else {
            format!(" Base legal: {}.", bases.join("; "))
        };
        t.push_str(&format!(
            "- {}: {}. {}.{}\n",
            item,
            brl(f.amount_cents),
            f.title,
            base
        ));
    }
    t.push_str(&format!("\nTotal contestado: {}.\n", brl(total_cents)));
    if total_cents < plain_sum {
        t.push_str(OVERLAP_NOTE);
    }
    t.push('\n');

    let double_rule = double_rule(bill.kind);
    match paid {
        Some(true) => t.push_str(&format!(
            "Como a fatura já foi paga, peço a devolução em dobro do valor cobrado indevidamente ({}), com correção monetária e juros, conforme o art. 42 do Código de Defesa do Consumidor{double_rule}.\n",
            brl(total_cents.saturating_mul(2)),
        )),
        _ => match bill.kind {
            BillKind::Telecom => t.push_str(
                "Peço o cancelamento dessas cobranças e a emissão de uma nova fatura sem esses valores. Se a fatura já tiver sido paga, peço a devolução em dobro, conforme o art. 42 do Código de Defesa do Consumidor.\n",
            ),
            // Fatura em aberto: suspensão da parcela questionada (REN 1000 art. 413), sem dobro.
            BillKind::Energy => t.push_str(&format!(
                "Peço a suspensão imediata da parcela contestada, conforme o art. 413 da REN ANEEL 1.000/2021, o cancelamento dessas cobranças e a emissão de uma nova fatura sem esses valores. Se a fatura já tiver sido paga, peço a devolução em dobro, conforme o art. 42 do Código de Defesa do Consumidor{double_rule}.\n",
            )),
            // No extrato o valor já saiu da conta: estorno, e o dobro do CDC.
            BillKind::BankStatement => t.push_str(
                "Peço o cancelamento dessas cobranças e o estorno dos valores na minha conta. Como eles já foram debitados, peço a devolução em dobro, conforme o art. 42 do Código de Defesa do Consumidor.\n",
            ),
            BillKind::CardBill => t.push_str(
                "Peço o cancelamento dessas cobranças e o estorno dos valores na próxima fatura. Se a fatura já tiver sido paga, peço a devolução em dobro, conforme o art. 42 do Código de Defesa do Consumidor.\n",
            ),
        },
    }
    match bill.kind {
        BillKind::Telecom => t.push_str(
            "Lembro que a operadora tem até 30 dias para responder a esta contestação.\n",
        ),
        BillKind::Energy => t.push_str(
            "Lembro que a distribuidora tem até 5 dias úteis para resolver esta reclamação (10 dias úteis se precisar de visita técnica), conforme o art. 408 da REN ANEEL 1.000/2021.\n",
        ),
        BillKind::BankStatement | BillKind::CardBill => t.push_str(SAC_DEADLINE_TEXT),
    }
    match protocol.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => t.push_str(&format!(
            "\nEste pedido complementa o atendimento de protocolo {p}. Peço um novo número de protocolo para esta contestação.\n"
        )),
        None => t.push_str("\nPeço o número de protocolo deste atendimento.\n"),
    }
    t.push_str("\nObrigado.");

    Ok(Dispute {
        text: t,
        total_cents,
        steps: steps(bill.kind),
        deadlines: deadlines(bill.kind),
        disclaimer: DISCLAIMER.into(),
    })
}

/// Vai logo depois do "Total contestado" quando o total ficou menor que a soma simples.
const OVERLAP_NOTE: &str =
    "Algumas cobranças aparecem em mais de um problema e foram contadas uma vez só no total.\n";

/// Banco e cartão: pede resposta em 7 dias corridos, sem citar decreto. O Decreto
/// 13.135/2026 (SAC) dá esse prazo, mas não está claro se vale para todo banco
/// (docs/03, Banco: "a validar").
const SAC_DEADLINE_TEXT: &str = "Peço uma resposta em até 7 dias corridos.\n";

/// Norma setorial do dobro: RGC art. 64 (telecom) ou REN 1000 art. 323 (energia).
/// Banco e cartão: só o CDC art. 42 (sem norma setorial do dobro).
fn double_rule(kind: BillKind) -> &'static str {
    match kind {
        BillKind::Telecom => {
            " e o art. 64 do Regulamento Geral de Direitos do Consumidor de Telecomunicações (Anatel)"
        }
        BillKind::Energy => " e o art. 323 da REN ANEEL 1.000/2021",
        BillKind::BankStatement | BillKind::CardBill => "",
    }
}

/// Tamanho máximo do protocolo anotado (os de operadora têm 13 a 20 dígitos).
pub const PROTOCOL_MAX_LEN: usize = 30;

/// Protocolo aceito: vazio (= não informado) ou só dígitos e hífen, até
/// `PROTOCOL_MAX_LEN`. Quem chama deve passar o texto já sem espaços nas pontas.
pub fn protocol_is_valid(p: &str) -> bool {
    p.len() <= PROTOCOL_MAX_LEN && p.chars().all(|c| c.is_ascii_digit() || c == '-')
}

/// Roteiro de ligação ao SAC (RF17), em texto fixo e sem IA: apresentar-se, citar o
/// mês, citar cada item e o valor, pedir o estorno e pedir o protocolo.
/// A seleção já deve ter sido validada por [`build`].
pub fn call_script(
    bill: &ExtractedBill,
    selected: &[&Finding],
    paid: Option<bool>,
) -> Vec<DisputeCallStep> {
    let step = |title: &str, say: String| DisputeCallStep {
        title: title.into(),
        say,
    };
    let total = deduped_total(selected);
    let month = month_pt(&bill.reference_month);
    let due = bill.due_date.format("%d/%m/%Y");

    let (cliente, onde) = match bill.kind {
        BillKind::BankStatement => ("cliente de", "no extrato da minha conta"),
        BillKind::CardBill => ("cliente de", "na fatura do meu cartão"),
        BillKind::Telecom | BillKind::Energy => ("cliente da", "na minha fatura"),
    };
    let mut roteiro = vec![
        step(
            "Apresente-se",
            format!(
                "Olá. Sou {cliente} {} e estou ligando para contestar cobranças {onde}. Quando o atendente pedir, informe seus dados para ele achar o cadastro.",
                bill.provider_name
            ),
        ),
        match bill.kind {
            BillKind::BankStatement => step(
                "Diga o mês do extrato",
                format!("Quero falar das tarifas do extrato de {month}, com período até {due}."),
            ),
            _ => step(
                "Diga o mês da fatura",
                format!("Quero falar da fatura de {month}, com vencimento em {due}."),
            ),
        },
    ];

    let n = selected.len();
    for (i, f) in selected.iter().enumerate() {
        let bases: Vec<&str> = f.legal_basis.iter().map(|l| l.label.as_str()).collect();
        let base = if bases.is_empty() {
            String::new()
        } else {
            format!(" Base legal: {}.", bases.join("; "))
        };
        roteiro.push(step(
            &format!("Cite o item {} de {n}", i + 1),
            format!(
                "Tem uma cobrança de \"{}\", no valor de {}. {}.{}",
                item_label(bill, f),
                brl(f.amount_cents),
                f.title,
                base
            ),
        ));
    }

    let estorno = match (paid, bill.kind) {
        (Some(true), kind) => format!(
            "Como a fatura já foi paga, peço a devolução em dobro do valor cobrado indevidamente ({}), conforme o art. 42 do Código de Defesa do Consumidor{}.",
            brl(total.saturating_mul(2)),
            double_rule(kind)
        ),
        (_, BillKind::Telecom) => format!(
            "O total contestado é {}. Peço o cancelamento dessas cobranças e uma nova fatura sem esses valores. Se eu já tiver pago, peço a devolução em dobro.",
            brl(total)
        ),
        (_, BillKind::Energy) => format!(
            "O total contestado é {}. Peço a suspensão imediata da parcela contestada (art. 413 da REN ANEEL 1.000/2021), o cancelamento dessas cobranças e uma nova fatura sem esses valores. Se eu já tiver pago, peço a devolução em dobro.",
            brl(total)
        ),
        (_, BillKind::BankStatement) => format!(
            "O total contestado é {}. Peço o cancelamento dessas cobranças e o estorno na minha conta. Como o valor já foi debitado, peço a devolução em dobro.",
            brl(total)
        ),
        (_, BillKind::CardBill) => format!(
            "O total contestado é {}. Peço o cancelamento dessas cobranças e o estorno na próxima fatura. Se eu já tiver pago, peço a devolução em dobro.",
            brl(total)
        ),
    };
    roteiro.push(step("Peça o estorno", estorno));
    roteiro.push(step(
        "Peça o número do protocolo",
        "Por favor, me informe o número do protocolo deste atendimento e em quanto tempo vou receber a resposta. Anote o número no campo abaixo.".into(),
    ));
    roteiro
}

fn item_label(bill: &ExtractedBill, f: &Finding) -> String {
    let names: Vec<&str> = f
        .item_refs
        .iter()
        .filter_map(|id| bill.items.iter().find(|i| &i.id == id))
        .map(|i| i.description.as_str())
        .collect();
    if names.is_empty() {
        f.title.clone()
    } else {
        names.join(" + ")
    }
}

/// Roteiro de onde reclamar, na ordem (RF12).
pub fn steps(kind: BillKind) -> Vec<DisputeStep> {
    let s = |title: &str, description: &str, url: Option<&str>| DisputeStep {
        title: title.into(),
        description: description.into(),
        url: url.map(Into::into),
    };
    match kind {
        BillKind::Telecom => vec![
            s(
                "SAC da operadora",
                "Ligue ou use o chat da operadora, envie o texto e anote o número de protocolo.",
                None,
            ),
            s(
                "Anatel",
                "Sem resposta em 30 dias, ou com resposta ruim, registre uma reclamação na Anatel com o protocolo.",
                Some("https://www.gov.br/anatel/pt-br/consumidor/reclamacoes"),
            ),
            s(
                "consumidor.gov.br",
                "Se ainda não resolver, registre no consumidor.gov.br. A empresa costuma responder em até 10 dias.",
                Some("https://www.consumidor.gov.br"),
            ),
        ],
        BillKind::Energy => vec![
            s(
                "Distribuidora",
                "Fale com a distribuidora de energia, envie o texto e anote o número de protocolo. Ela tem até 5 dias úteis para resolver.",
                None,
            ),
            s(
                "Ouvidoria",
                "Sem solução no prazo, procure a ouvidoria da distribuidora com o protocolo do primeiro contato. Ela responde em até 10 dias úteis.",
                None,
            ),
            s(
                "ANEEL",
                "Se a ouvidoria não resolver, registre uma reclamação na ANEEL: telefone 167, app ANEEL Consumidor ou site.",
                Some("https://www.gov.br/aneel/pt-br/consumidores/como-registrar-reclamacao"),
            ),
            s(
                "consumidor.gov.br",
                "Você também pode registrar no consumidor.gov.br.",
                Some("https://www.consumidor.gov.br"),
            ),
        ],
        BillKind::BankStatement | BillKind::CardBill => {
            let sac = if kind == BillKind::BankStatement {
                "SAC do banco"
            } else {
                "SAC do cartão"
            };
            vec![
                s(
                    sac,
                    "Fale pelo app, chat ou telefone, envie o texto e anote o número de protocolo. Peça resposta em até 7 dias.",
                    None,
                ),
                s(
                    "Ouvidoria",
                    "Sem solução no SAC, procure a ouvidoria da instituição com o protocolo. Ela tem até 10 dias úteis para responder.",
                    None,
                ),
                s(
                    "Banco Central",
                    "Se ainda não resolver, registre uma reclamação no Banco Central com os protocolos (precisa de conta gov.br prata ou ouro). No Registrato, também do Banco Central, você vê suas contas e dívidas.",
                    Some(BCB_RECLAMACAO_URL),
                ),
                s(
                    "consumidor.gov.br",
                    "Você também pode registrar no consumidor.gov.br. A empresa costuma responder em até 10 dias.",
                    Some("https://www.consumidor.gov.br"),
                ),
            ]
        }
    }
}

/// Página oficial do Banco Central para registrar reclamação contra banco ou cartão.
pub const BCB_RECLAMACAO_URL: &str = "https://www.bcb.gov.br/acessoinformacao/registrar_reclamacao";

/// Prazos exibidos junto do roteiro.
pub fn deadlines(kind: BillKind) -> Vec<String> {
    match kind {
        BillKind::Telecom => vec![
            "A operadora tem 30 dias para responder".into(),
            "Você pode contestar cobranças de até 3 anos".into(),
        ],
        BillKind::Energy => vec![
            "A distribuidora tem 5 dias úteis para resolver (10 com visita técnica)".into(),
            "A ouvidoria tem 10 dias úteis para responder".into(),
            "Guarde o número de protocolo de cada contato".into(),
        ],
        BillKind::BankStatement | BillKind::CardBill => vec![
            "Peça a resposta do SAC em até 7 dias corridos".into(),
            "A ouvidoria tem até 10 dias úteis para responder".into(),
            "Na reclamação ao Banco Central, a instituição tem até 10 dias úteis".into(),
            "Guarde o número de protocolo de cada contato".into(),
        ],
    }
}

const MESES: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];

/// "2026-10" -> "outubro de 2026" (ou o texto original, se inválido).
fn month_pt(ym: &str) -> String {
    let parsed = ym
        .split_once('-')
        .and_then(|(y, m)| Some((y, m.parse::<usize>().ok()?)))
        .filter(|(_, m)| (1..=12).contains(m));
    match parsed {
        Some((y, m)) => format!("{} de {}", MESES[m - 1], y),
        None => ym.to_string(),
    }
}

#[cfg(test)]
mod tests;
