//! RF16: comparação entre duas faturas (docs/02, docs/04).
//! Cálculo puro e determinístico, sem IA: casa os itens pela descrição normalizada.

use std::cmp::Reverse;

use humanobill_core::{Cents, ComparedItem, Comparison, ExtractedBill, ItemCategory};

use crate::text::{normalized, tokens};

/// Por que duas faturas não podem ser comparadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompareError {
    /// Empresa (ou tipo de conta) diferente.
    DifferentProvider,
    /// Mesmo mês de referência.
    SameMonth,
}

/// Item de uma fatura, já somado quando a descrição se repete.
struct Line {
    key: String,
    description: String,
    category: ItemCategory,
    cents: Cents,
}

/// Chave de casamento: descrição sem caixa, acento e pontuação, e sem os números soltos
/// ("Parcela do aparelho 3/12" e "4/12" são o mesmo item; "324 kWh" e "198 kWh" também).
fn key(description: &str) -> String {
    let all = tokens(description);
    let words: Vec<&str> = all
        .iter()
        .map(String::as_str)
        .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
        .collect();
    if words.is_empty() {
        all.join(" ")
    } else {
        words.join(" ")
    }
}

/// Itens da fatura na ordem original; descrições repetidas viram uma linha só, com a soma.
fn lines(bill: &ExtractedBill) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    for item in &bill.items {
        let k = key(&item.description);
        match out.iter_mut().find(|l| l.key == k) {
            Some(l) => l.cents = l.cents.saturating_add(item.amount_cents),
            None => out.push(Line {
                key: k,
                description: item.description.clone(),
                category: item.category,
                cents: item.amount_cents,
            }),
        }
    }
    out
}

/// Variação em %, com 1 casa, arredondada com meio para longe do zero.
/// `None` quando o valor anterior é zero. Usa inteiros para não depender de float na conta.
fn pct(delta: Cents, before: Cents) -> Option<f64> {
    if before == 0 {
        return None;
    }
    let num = i128::from(delta) * 1000;
    let den = i128::from(before).abs();
    let tenths = (num.abs() * 2 + den) / (2 * den);
    let signed = if num < 0 { -tenths } else { tenths };
    Some(signed as f64 / 10.0)
}

/// Serviço adicional que passou a custar algo é cobrança nova.
fn is_new_charge(category: ItemCategory, before: Cents, after: Cents) -> bool {
    category == ItemCategory::ServicoAdicional && before == 0 && after > 0
}

fn added(l: &Line) -> ComparedItem {
    ComparedItem {
        description: l.description.clone(),
        category: l.category,
        before_cents: None,
        after_cents: Some(l.cents),
        delta_cents: l.cents,
        delta_pct: None,
        new_charge: is_new_charge(l.category, 0, l.cents),
    }
}

fn removed(l: &Line) -> ComparedItem {
    ComparedItem {
        description: l.description.clone(),
        category: l.category,
        before_cents: Some(l.cents),
        after_cents: None,
        delta_cents: 0i64.saturating_sub(l.cents),
        delta_pct: None,
        new_charge: false,
    }
}

fn both(before: &Line, after: &Line) -> ComparedItem {
    let delta = after.cents.saturating_sub(before.cents);
    ComparedItem {
        description: after.description.clone(),
        category: after.category,
        before_cents: Some(before.cents),
        after_cents: Some(after.cents),
        delta_cents: delta,
        delta_pct: pct(delta, before.cents),
        new_charge: is_new_charge(after.category, before.cents, after.cents),
    }
}

/// Maiores variações primeiro (a ordem de leitura da fatura desempata).
fn by_impact(items: &mut [ComparedItem]) {
    items.sort_by_key(|i| Reverse(i.delta_cents.unsigned_abs()));
}

/// Compara duas faturas, em qualquer ordem: a de mês mais antigo vira o "antes".
pub fn compare(a: &ExtractedBill, b: &ExtractedBill) -> Result<Comparison, CompareError> {
    if a.kind != b.kind || normalized(&a.provider_name) != normalized(&b.provider_name) {
        return Err(CompareError::DifferentProvider);
    }
    let (ma, mb) = (a.reference_month.trim(), b.reference_month.trim());
    if ma == mb {
        return Err(CompareError::SameMonth);
    }
    // "YYYY-MM" com zero à esquerda ordena certo como texto.
    let (before, after) = if ma < mb { (a, b) } else { (b, a) };

    let old = lines(before);
    let new = lines(after);
    let (mut added_items, mut changed, mut unchanged) = (Vec::new(), Vec::new(), Vec::new());
    for n in &new {
        match old.iter().find(|o| o.key == n.key) {
            None => added_items.push(added(n)),
            Some(o) if o.cents == n.cents => unchanged.push(both(o, n)),
            Some(o) => changed.push(both(o, n)),
        }
    }
    let mut removed_items: Vec<ComparedItem> = old
        .iter()
        .filter(|o| !new.iter().any(|n| n.key == o.key))
        .map(removed)
        .collect();
    by_impact(&mut added_items);
    by_impact(&mut changed);
    by_impact(&mut removed_items);

    let total_delta = after.total_cents.saturating_sub(before.total_cents);
    Ok(Comparison {
        kind: after.kind,
        provider_name: after.provider_name.clone(),
        before_month: before.reference_month.clone(),
        after_month: after.reference_month.clone(),
        before_total_cents: before.total_cents,
        after_total_cents: after.total_cents,
        total_delta_cents: total_delta,
        total_delta_pct: pct(total_delta, before.total_cents),
        added: added_items,
        removed: removed_items,
        changed,
        unchanged,
    })
}

#[cfg(test)]
mod tests;
