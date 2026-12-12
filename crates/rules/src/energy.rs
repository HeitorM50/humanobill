//! Regras de energia ENE-01 a ENE-08 (docs/03, seção Energia).
//! ENE-06 (recálculo da tarifa) é Could: conservadora, só para distribuidoras da
//! tabela de tarifas da ANEEL (a demo, com a fictícia Luzia Energia, não muda).
//!
//! Cada função devolve a severidade **pretendida** pela regra. O rebaixamento
//! de regras "a validar" (hoje ENE-05 e ENE-06) é feito pelo motor (`crate::cap`).
//!
//! Contas em centavos e kWh inteiros. Estimativas de "valor envolvido" (ENE-02,
//! ENE-04) arredondam para baixo, para nunca inflar o valor contestado.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use chrono::{Datelike, NaiveDate};
use humanobill_core::{
    Answer, Answers, BillItem, Cents, ExtractedBill, ItemCategory, Question, QuestionKind,
    ReadingType, Severity, TariffFlag,
};

use crate::Output;
use crate::shared::{dias, draft, items_of, late_fee_items, pct_round, sum, sum_mismatch};
use crate::text::{brl, fold, has_word, tokens};

/// Folga de arredondamento na multa e nos juros (docs/03, "Tolerâncias recomendadas").
pub(crate) const ENE01_TOLERANCE_CENTS: Cents = 5;

/// ENE-02: consumo atípico se passar de média × 14/10 (heurística do produto).
const SPIKE_NUM: i64 = 14;
const SPIKE_DEN: i64 = 10;
/// ENE-02: meses de histórico exigidos e usados.
const MIN_HISTORY: usize = 3;
const MAX_HISTORY: usize = 12;

/// ENE-04: ciclo do grupo B (REN 1000 art. 260) e exceção do § 1º.
const CYCLE_MIN: i64 = 27;
const CYCLE_MAX: i64 = 33;
const CYCLE_EXCEPTION_MIN: i64 = 15;
const CYCLE_EXCEPTION_MAX: i64 = 47;

pub(crate) const Q_ENE04_CYCLE: &str = "ENE-04:ciclo";

/// ENE-07: palavras (sem acento) que indicam cobrança que não é energia.
const EXTRA_KEYWORDS: &[&str] = &[
    "seguro",
    "doacao",
    "doacoes",
    "assinatura",
    "clube",
    "contribuicao",
    "contribuicoes",
    "assistencia",
    "protecao",
    "revista",
    "capitalizacao",
];

/// ENE-07: palavras da contribuição de iluminação pública (CIP/COSIP), que é devida.
const PUBLIC_LIGHTING_WORDS: &[&str] = &["iluminacao", "ilum", "cip", "cosip"];

/// Tabela de bandeiras embutida em tempo de compilação (fonte: ANEEL,
/// fixtures/tariffs/bandeiras-oficiais.md). Sem I/O em tempo de execução.
const FLAGS_JSON: &str = include_str!("../../../fixtures/tariffs/bandeiras.json");

/// Tarifas homologadas (TE e TUSD, B1 residencial convencional) de algumas
/// distribuidoras, geradas do dado aberto da ANEEL por scripts/aneel. Sem I/O.
const TARIFFS_JSON: &str = include_str!("../../../fixtures/tariffs/tarifas.json");

/// ENE-06: folga sobre a tarifa homologada (docs/03).
const ENE06_TOLERANCE_PCT: i64 = 2;
/// ENE-06: ciclo máximo avaliado (dias), para não varrer períodos absurdos.
const ENE06_MAX_DAYS: i64 = 400;
/// ENE-06: palavras de outra modalidade (tarifa branca, geração distribuída).
const ENE06_SKIP_WORDS: &[&str] = &[
    "branca",
    "ponta",
    "intermediario",
    "scee",
    "injetada",
    "compensada",
];

fn q_ene07(item_id: &str) -> String {
    format!("ENE-07:{item_id}")
}

fn energy_lines(bill: &ExtractedBill) -> Vec<&BillItem> {
    items_of(bill, ItemCategory::Energia)
}

/// `floor(value * num / den)` para `value, num >= 0`, `den > 0`.
fn share_floor(value: Cents, num: i64, den: i64) -> Cents {
    if den <= 0 || value <= 0 || num <= 0 {
        return 0;
    }
    let v = i128::from(value) * i128::from(num) / i128::from(den);
    Cents::try_from(v).unwrap_or(Cents::MAX)
}

// ---------- ENE-01 ----------

/// ENE-01: multa acima de 2% ou juros acima de 1% ao mês pro rata die
/// (REN 1000 art. 343), sobre a base declarada em `late_fees`.
pub(crate) fn ene01(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(fees) = bill.late_fees.as_ref().filter(|f| f.base_cents > 0) else {
        return out;
    };
    let fine_cap = pct_round(fees.base_cents, 2, 100);
    let days = Cents::from(fees.days_late);
    let interest_cap = pct_round(fees.base_cents, days, 3_000);

    let fine_excess = (fees.fine_cents > fine_cap.saturating_add(ENE01_TOLERANCE_CENTS))
        .then(|| fees.fine_cents - fine_cap);
    let interest_excess = (fees.interest_cents
        > interest_cap.saturating_add(ENE01_TOLERANCE_CENTS))
    .then(|| fees.interest_cents - interest_cap);

    let fine_items = late_fee_items(bill, &["multa"]);
    let interest_items = late_fee_items(bill, &["juro", "mora"]);
    let same_refs = fine_items
        .iter()
        .map(|i| &i.id)
        .eq(interest_items.iter().map(|i| &i.id));

    match (fine_excess, interest_excess) {
        // Mesmo item (ou nenhum) para multa e juros: um achado só, para o id ser único.
        (Some(f), Some(j)) if same_refs => out.findings.push(draft(
            Severity::Unlawful,
            "Multa e juros de atraso acima do limite".into(),
            format!(
                "Multa de {} e juros de {} passam do limite da ANEEL: multa até 2% e juros de \
                 1% ao mês.",
                brl(fees.fine_cents),
                brl(fees.interest_cents)
            ),
            &fine_items,
            f.saturating_add(j),
        )),
        (f, j) => {
            if let Some(f) = f {
                out.findings.push(draft(
                    Severity::Unlawful,
                    "Multa por atraso acima de 2%".into(),
                    format!(
                        "A multa foi {}, mais que 2% do valor em atraso ({}). A ANEEL permite \
                         no máximo 2%.",
                        brl(fees.fine_cents),
                        brl(fine_cap)
                    ),
                    &fine_items,
                    f,
                ));
            }
            if let Some(j) = j {
                out.findings.push(draft(
                    Severity::Unlawful,
                    "Juros de atraso acima de 1% ao mês".into(),
                    format!(
                        "Os juros foram {}. Para {} de atraso, 1% ao mês daria no máximo {}.",
                        brl(fees.interest_cents),
                        dias(days),
                        brl(interest_cap)
                    ),
                    &interest_items,
                    j,
                ));
            }
        }
    }
    out
}

// ---------- ENE-02 ----------

/// ENE-02: consumo do mês acima de 1,4 × a média do histórico (até 12 meses,
/// mínimo 3, sem o próprio mês de referência). Sempre `suspeito`.
pub(crate) fn ene02(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(e) = bill.energy.as_ref() else {
        return out;
    };
    let mut hist: Vec<_> = e
        .history
        .iter()
        .filter(|p| p.month != bill.reference_month)
        .collect();
    hist.sort_by(|a, b| a.month.cmp(&b.month));
    let recent = &hist[hist.len().saturating_sub(MAX_HISTORY)..];
    if recent.len() < MIN_HISTORY {
        return out;
    }
    let n = i64::try_from(recent.len()).unwrap_or(i64::MAX);
    let total: i64 = recent.iter().map(|p| i64::from(p.kwh)).sum();
    let kwh = i64::from(e.consumption_kwh);
    // kwh > (total / n) × 14/10  <=>  kwh × n × 10 > total × 14 (sem divisão).
    if kwh * n * SPIKE_DEN <= total * SPIKE_NUM {
        return out;
    }
    let energy = energy_lines(bill);
    // Parte do valor da energia acima da média: valor × (kwh − média) / kwh.
    let excess = share_floor(sum(&energy), kwh * n - total, kwh * n);
    let avg = (total + n / 2) / n;
    let explanation = if total == 0 {
        format!(
            "Você gastou {kwh} kWh, e a sua média era 0 kWh. Pode ser erro de leitura: peça a \
             revisão à distribuidora."
        )
    } else {
        let pct = (kwh * n - total) * 100 / total;
        format!(
            "Você gastou {kwh} kWh, {pct}% acima da sua média de {avg} kWh. Pode ser erro de \
             leitura: peça a revisão à distribuidora."
        )
    };
    out.findings.push(draft(
        Severity::Suspicious,
        "Consumo muito acima da sua média".into(),
        explanation,
        &energy,
        excess,
    ));
    out
}

// ---------- ENE-03 ----------

/// ENE-03: leitura estimada ou pela média (REN 1000 arts. 283, 288 e 289). Sempre `suspeito`.
pub(crate) fn ene03(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(e) = bill.energy.as_ref() else {
        return out;
    };
    let (title, how) = match e.reading_type {
        ReadingType::Real => return out,
        ReadingType::Estimada => ("Leitura estimada, não real", "leitura estimada"),
        ReadingType::Media => ("Leitura pela média, não real", "leitura pela média"),
    };
    let energy = energy_lines(bill);
    out.findings.push(draft(
        Severity::Suspicious,
        title.into(),
        format!(
            "Esta conta usou {how}, não a do seu medidor. Isso só vale em casos específicos: \
             peça a leitura real."
        ),
        &energy,
        sum(&energy),
    ));
    out
}

// ---------- ENE-04 ----------

/// ENE-04: ciclo de leitura fora de 27 a 33 dias (REN 1000 art. 260). Pergunta se
/// é a primeira conta ou mudança de rota (§ 1º: 15 a 47 dias). Sempre `suspeito`.
pub(crate) fn ene04(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(e) = bill.energy.as_ref() else {
        return out;
    };
    let days = (e.reading_curr_date - e.reading_prev_date).num_days();
    if days <= 0 || (CYCLE_MIN..=CYCLE_MAX).contains(&days) {
        return out;
    }
    out.questions.push(Question {
        id: Q_ENE04_CYCLE.into(),
        rule_id: "ENE-04".into(),
        item_id: None,
        text: "Esta é a sua primeira conta, ou a distribuidora avisou que mudou a data de \
               leitura?"
            .into(),
        kind: QuestionKind::YesNo,
    });
    let exception = matches!(answers.get(Q_ENE04_CYCLE), Some(Answer::Yes))
        && (CYCLE_EXCEPTION_MIN..=CYCLE_EXCEPTION_MAX).contains(&days);
    if exception {
        return out;
    }
    let energy = energy_lines(bill);
    let (explanation, amount) = if days > CYCLE_MAX {
        (
            format!(
                "A leitura cobriu {}; o normal é de 27 a 33. Acima disso, a cobrança deve ser \
                 limitada a 33 dias.",
                dias(days)
            ),
            // Art. 285: proporcionaliza a 33 dias; excesso = valor × (dias − 33) / dias.
            share_floor(sum(&energy), days - CYCLE_MAX, days),
        )
    } else {
        (
            format!(
                "A leitura cobriu {}; o normal é de 27 a 33. Confira se a distribuidora avisou a \
                 mudança de data.",
                dias(days)
            ),
            0,
        )
    };
    out.findings.push(draft(
        Severity::Suspicious,
        "Período de leitura fora do padrão".into(),
        explanation,
        &energy,
        amount,
    ));
    out
}

// ---------- ENE-05 ----------

/// Bandeira de cada mês ("YYYY-MM"), lida uma vez da tabela embutida.
/// Tabela malformada vira tabela vazia (ENE-05 não avalia); um teste garante que ela é válida.
pub(crate) fn flag_table() -> &'static BTreeMap<String, TariffFlag> {
    static TABLE: OnceLock<BTreeMap<String, TariffFlag>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(FLAGS_JSON) else {
            return BTreeMap::new();
        };
        let Some(months) = v.get("meses").and_then(|m| m.as_object()) else {
            return BTreeMap::new();
        };
        months
            .iter()
            .filter_map(|(m, f)| {
                let flag = serde_json::from_value::<TariffFlag>(f.clone()).ok()?;
                Some((m.clone(), flag))
            })
            .collect()
    })
}

fn flag_rank(f: TariffFlag) -> u8 {
    match f {
        TariffFlag::Verde => 0,
        TariffFlag::Amarela => 1,
        TariffFlag::Vermelha1 => 2,
        TariffFlag::Vermelha2 => 3,
        TariffFlag::Escassez => 4,
    }
}

fn flag_name(f: TariffFlag) -> &'static str {
    match f {
        TariffFlag::Verde => "verde",
        TariffFlag::Amarela => "amarela",
        TariffFlag::Vermelha1 => "vermelha patamar 1",
        TariffFlag::Vermelha2 => "vermelha patamar 2",
        TariffFlag::Escassez => "escassez hídrica",
    }
}

/// Cor da bandeira escrita no texto ("vermelha patamar 1", "VERMELHA P1", "amarela").
/// `None` se não houver cor, se houver mais de uma, ou se for vermelha sem patamar.
pub(crate) fn parse_flag(text: &str) -> Option<TariffFlag> {
    let t = tokens(text);
    let colors: Vec<&str> = ["escassez", "amarela", "verde", "vermelha", "vermelho"]
        .into_iter()
        .filter(|c| has_word(&t, c))
        .collect();
    match colors.as_slice() {
        ["escassez"] => Some(TariffFlag::Escassez),
        ["amarela"] => Some(TariffFlag::Amarela),
        ["verde"] => Some(TariffFlag::Verde),
        ["vermelha"] | ["vermelho"] => red_level(&fold(text)),
        _ => None,
    }
}

/// Patamar logo depois de "vermelha": "patamar 1", "pat. 2", "p1", "1", "ii".
/// Número seguido de vírgula/ponto e dígito é valor ("vermelha 1,00"), não patamar.
fn red_level(folded: &str) -> Option<TariffFlag> {
    let start = folded.find("vermelh")?;
    let rest = &folded[start..];
    let rest = rest.trim_start_matches(|c: char| c.is_alphabetic());
    let mut rest = skip_separators(rest);
    for prefix in ["patamar", "pat", "p"] {
        if let Some(r) = rest.strip_prefix(prefix) {
            rest = skip_separators(r);
            break;
        }
    }
    let mut chars = rest.chars();
    let level = match (chars.next(), chars.next(), chars.next()) {
        (Some('1'), next, after) if !is_number_tail(next, after) => TariffFlag::Vermelha1,
        (Some('2'), next, after) if !is_number_tail(next, after) => TariffFlag::Vermelha2,
        (Some('i'), Some('i'), next) if !next.is_some_and(char::is_alphanumeric) => {
            TariffFlag::Vermelha2
        }
        (Some('i'), next, _) if !next.is_some_and(char::is_alphanumeric) => TariffFlag::Vermelha1,
        _ => return None,
    };
    Some(level)
}

/// Pula espaços, pontos e hífens no começo.
fn skip_separators(s: &str) -> &str {
    s.trim_start_matches(|c: char| c.is_whitespace() || c == '.' || c == '-')
}

/// O dígito continua um número ("12", "1,00", "1.5")?
fn is_number_tail(next: Option<char>, after: Option<char>) -> bool {
    match next {
        Some(c) if c.is_ascii_digit() => true,
        Some(',' | '.') => after.is_some_and(|c| c.is_ascii_digit()),
        _ => false,
    }
}

/// Meses (YYYY-MM) que o ciclo de leitura toca, do mês da leitura anterior ao da atual.
fn cycle_months(prev: NaiveDate, curr: NaiveDate) -> Vec<String> {
    let first = prev.year() * 12 + prev.month0() as i32;
    let last = curr.year() * 12 + curr.month0() as i32;
    (first..=last)
        .map(|m| format!("{}-{:02}", m.div_euclid(12), m.rem_euclid(12) + 1))
        .collect()
}

/// "a", "a ou b", "a, b ou c".
fn or_list(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [init @ .., last] => format!("{} ou {last}", init.join(", ")),
    }
}

/// ENE-05: bandeira cobrada que não é a de nenhum mês tocado pelo ciclo de
/// leitura (tolerância de docs/03 até a proporcionalidade ser validada).
/// Regra "a validar": o motor nunca deixa sair `indevido`.
pub(crate) fn ene05(bill: &ExtractedBill, _answers: &Answers) -> Output {
    let mut out = Output::default();
    let Some(e) = bill.energy.as_ref() else {
        return out;
    };
    if e.reading_curr_date < e.reading_prev_date {
        return out;
    }
    let table = flag_table();
    let mut allowed: Vec<TariffFlag> = Vec::new();
    for m in cycle_months(e.reading_prev_date, e.reading_curr_date) {
        // Mês sem dado na tabela: não avalia.
        let Some(&f) = table.get(&m) else {
            return out;
        };
        if !allowed.contains(&f) {
            allowed.push(f);
        }
    }

    // Bandeira de cada item: a escrita nele; senão, a declarada na fatura.
    // Sem item de bandeira, compara só a declarada (ex.: verde, que não tem adicional).
    let flag_items = items_of(bill, ItemCategory::Bandeira);
    let mut charged: BTreeMap<u8, (TariffFlag, Vec<&BillItem>)> = BTreeMap::new();
    for item in flag_items.iter().copied() {
        let flag = parse_flag(&item.description)
            .or_else(|| parse_flag(&item.original_text))
            .or(e.tariff_flag);
        if let Some(f) = flag {
            charged
                .entry(flag_rank(f))
                .or_insert((f, Vec::new()))
                .1
                .push(item);
        }
    }
    if let (true, Some(f)) = (flag_items.is_empty(), e.tariff_flag) {
        charged.insert(flag_rank(f), (f, Vec::new()));
    }

    let names: Vec<&str> = allowed.iter().map(|f| flag_name(*f)).collect();
    // Só acusa bandeira MAIS CARA que todas as vigentes no ciclo: cobrar uma mais
    // barata não prejudica o consumidor.
    let max_allowed = allowed.iter().map(|f| flag_rank(*f)).max().unwrap_or(0);
    for (flag, items) in charged
        .into_values()
        .filter(|(f, _)| !allowed.contains(f) && flag_rank(*f) > max_allowed)
    {
        out.findings.push(draft(
            Severity::Suspicious,
            "Bandeira diferente da definida pela ANEEL".into(),
            format!(
                // No máximo 23 palavras: 4 cores vigentes + a cobrada.
                "A conta cobra bandeira {}, mas a ANEEL definiu {} no período da leitura.",
                flag_name(flag),
                or_list(&names)
            ),
            &items,
            sum(&items),
        ));
    }
    out
}

// ---------- ENE-06 ----------

/// Uma vigência de tarifa homologada, em centavos por MWh (sem impostos e sem bandeira).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Validity {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub tusd: i64,
    pub te: i64,
}

/// Distribuidora da tabela de tarifas: nome de exibição, nomes normalizados
/// aceitos na fatura e vigências em ordem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Distributor {
    pub name: String,
    pub keys: Vec<String>,
    pub validities: Vec<Validity>,
}

/// Lê a tabela de tarifas (formato de `fixtures/tariffs/tarifas.json`).
/// Entrada malformada é ignorada: a ENE-06 só não avalia aquela distribuidora.
pub(crate) fn parse_tariffs(json: &str) -> Vec<Distributor> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(list) = v.get("distribuidoras").and_then(|d| d.as_array()) else {
        return Vec::new();
    };
    list.iter().filter_map(parse_distributor).collect()
}

fn parse_distributor(d: &serde_json::Value) -> Option<Distributor> {
    let names: Vec<&str> = d
        .get("nomes")?
        .as_array()?
        .iter()
        .filter_map(|n| n.as_str())
        .collect();
    let keys: Vec<String> = names
        .iter()
        .map(|n| distributor_key(n))
        .filter(|k| !k.is_empty())
        .collect();
    let mut validities: Vec<Validity> = d
        .get("vigencias")?
        .as_array()?
        .iter()
        .map(parse_validity)
        .collect::<Option<_>>()?;
    validities.sort_by_key(|v| v.start);
    let name = (*names.first()?).to_owned();
    (!keys.is_empty() && !validities.is_empty()).then_some(Distributor {
        name,
        keys,
        validities,
    })
}

fn parse_validity(v: &serde_json::Value) -> Option<Validity> {
    let day = |k: &str| NaiveDate::parse_from_str(v.get(k)?.as_str()?, "%Y-%m-%d").ok();
    // R$/MWh com 2 casas -> centavos/MWh.
    let cents = |k: &str| {
        let x = v.get(k)?.as_f64()?;
        let c = (x * 100.0).round();
        (c > 0.0 && c < 1e12).then_some(c as i64)
    };
    let (start, end) = (day("inicio")?, day("fim")?);
    (start <= end).then_some(Validity {
        start,
        end,
        tusd: cents("tusd_rs_mwh")?,
        te: cents("te_rs_mwh")?,
    })
}

/// Tabela de tarifas embutida (dado aberto da ANEEL, lida uma vez).
pub(crate) fn tariff_table() -> &'static [Distributor] {
    static TABLE: OnceLock<Vec<Distributor>> = OnceLock::new();
    TABLE.get_or_init(|| parse_tariffs(TARIFFS_JSON))
}

/// Nome comparável: sem acento, caixa e pontuação, e sem "S.A."/"Ltda".
fn distributor_key(name: &str) -> String {
    tokens(name)
        .into_iter()
        .filter(|t| !matches!(t.as_str(), "s" | "a" | "sa" | "ltda"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn find_distributor<'a>(table: &'a [Distributor], provider: &str) -> Option<&'a Distributor> {
    let key = distributor_key(provider);
    if key.is_empty() {
        return None;
    }
    table.iter().find(|d| d.keys.contains(&key))
}

/// Tarifa proporcional do ciclo (REN 1000 art. 173, § 2º): soma de tarifa × dias de
/// cada vigência, para TUSD e TE, e o número de dias. `None` se algum dia do ciclo
/// não tem vigência na tabela, ou se o ciclo é vazio ou longo demais.
fn cycle_tariff(
    validities: &[Validity],
    prev: NaiveDate,
    curr: NaiveDate,
) -> Option<(i64, i64, i64)> {
    let days = (curr - prev).num_days();
    if !(1..=ENE06_MAX_DAYS).contains(&days) {
        return None;
    }
    let (mut tusd, mut te) = (0_i64, 0_i64);
    for day in prev.iter_days().take(usize::try_from(days).ok()?) {
        let v = validities.iter().find(|v| v.start <= day && day <= v.end)?;
        tusd += v.tusd;
        te += v.te;
    }
    Some((tusd, te, days))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Component {
    Tusd,
    Te,
    /// Linha única com TE + TUSD.
    Both,
}

impl Component {
    fn label(self) -> &'static str {
        match self {
            Component::Tusd => "TUSD",
            Component::Te => "TE",
            Component::Both => "TE + TUSD",
        }
    }
}

fn item_words(item: &BillItem) -> Vec<String> {
    let mut t = tokens(&item.description);
    t.extend(tokens(&item.original_text));
    t
}

fn component(item: &BillItem) -> Option<Component> {
    let t = item_words(item);
    match (has_word(&t, "tusd"), t.iter().any(|w| w == "te")) {
        (true, true) => Some(Component::Both),
        (true, false) => Some(Component::Tusd),
        (false, true) => Some(Component::Te),
        (false, false) => None,
    }
}

/// Décimos de milésimo de real (R$ 0,0001) -> "R$ 0,5931".
fn brl4(v: i64) -> String {
    format!("R$ {},{:04}", v / 10_000, v % 10_000)
}

/// ENE-06: valor de TE/TUSD acima da tarifa homologada da distribuidora (com 2% de
/// folga), sem impostos. Só avalia distribuidora da tabela, com impostos destacados
/// em outras linhas e tarifa convencional. Sempre `suspeito`.
pub(crate) fn ene06(bill: &ExtractedBill, _answers: &Answers) -> Output {
    ene06_with(tariff_table(), bill)
}

fn ene06_with(table: &[Distributor], bill: &ExtractedBill) -> Output {
    let mut out = Output::default();
    let Some(e) = bill.energy.as_ref() else {
        return out;
    };
    let kwh = i64::from(e.consumption_kwh);
    let Some(dist) = find_distributor(table, &bill.provider_name) else {
        return out;
    };
    let energy = energy_lines(bill);
    // A tabela é sem impostos: sem imposto destacado, o preço da linha pode incluí-los.
    let has_taxes = bill
        .items
        .iter()
        .any(|i| i.category == ItemCategory::Imposto);
    // Tarifa branca e geração distribuída têm outras tarifas: fora da tabela.
    let other_modality = energy.iter().any(|i| {
        let t = item_words(i);
        ENE06_SKIP_WORDS.iter().any(|w| has_word(&t, w))
    });
    if kwh <= 0 || !has_taxes || other_modality {
        return out;
    }
    let Some((tusd, te, days)) =
        cycle_tariff(&dist.validities, e.reading_prev_date, e.reading_curr_date)
    else {
        return out;
    };

    let mut by_component: BTreeMap<Component, Vec<&BillItem>> = BTreeMap::new();
    for item in energy {
        if let Some(c) = component(item) {
            by_component.entry(c).or_default().push(item);
        }
    }
    for (comp, items) in by_component {
        // Tarifa × dias somada no ciclo, em centavos/MWh.
        let tariff_days = match comp {
            Component::Tusd => tusd,
            Component::Te => te,
            Component::Both => tusd + te,
        };
        let charged = i128::from(sum(&items));
        // Esperado (centavos) = tarifa média × kWh / 1000 = tariff_days × kWh / (1000 × dias).
        let num = i128::from(tariff_days) * i128::from(kwh);
        let den = 1_000 * i128::from(days);
        // Cobrado > esperado × (100 + 2)/100, sem divisão.
        if charged * den * 100 <= num * (100 + i128::from(ENE06_TOLERANCE_PCT)) {
            continue;
        }
        let expected_ceil = (num + den - 1) / den;
        let excess = Cents::try_from(charged - expected_ceil).unwrap_or(Cents::MAX);
        let charged_unit = i64::try_from(charged * 100 / i128::from(kwh)).unwrap_or(i64::MAX);
        let tariff_unit = (tariff_days + 5 * days) / (10 * days);
        out.findings.push(draft(
            Severity::Suspicious,
            format!("{} acima da tarifa da ANEEL", comp.label()),
            format!(
                "A conta cobra {} por kWh de {}. A tarifa da ANEEL para {} é {}, sem impostos. \
                 Peça a revisão.",
                brl4(charged_unit),
                comp.label(),
                dist.name,
                brl4(tariff_unit)
            ),
            &items,
            excess,
        ));
    }
    out
}

// ---------- ENE-07 ----------

/// ENE-07: cobrança que não é energia (seguro, doação, assinatura...). Sem resposta:
/// suspeito. "Não autorizei": indevido (pretendido). "Autorizei": ok.
pub(crate) fn ene07(bill: &ExtractedBill, answers: &Answers) -> Output {
    let mut out = Output::default();
    for item in bill.items.iter().filter(|i| is_extra(i)) {
        let qid = q_ene07(&item.id);
        out.questions.push(Question {
            id: qid.clone(),
            rule_id: "ENE-07".into(),
            item_id: Some(item.id.clone()),
            text: format!("Você autorizou {} na sua conta de luz?", item.description),
            kind: QuestionKind::YesNo,
        });
        let (severity, title, explanation) = match answers.get(&qid) {
            Some(Answer::No) => (
                Severity::Unlawful,
                format!("Cobrança não autorizada: {}", item.description),
                "Você disse que não autorizou esta cobrança. Serviço sem pedido não precisa ser \
                 pago e pode ser retirado da conta."
                    .to_owned(),
            ),
            Some(Answer::Yes) => (
                Severity::Ok,
                format!("Cobrança autorizada: {}", item.description),
                "Você confirmou que autorizou esta cobrança. Nada a contestar aqui.".to_owned(),
            ),
            _ => (
                Severity::Suspicious,
                format!("Cobrança extra na conta de luz: {}", item.description),
                "Isto não é energia. Na conta de luz, só pode entrar com sua autorização. Se não \
                 autorizou, peça a retirada."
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

fn is_extra(item: &BillItem) -> bool {
    match item.category {
        ItemCategory::Energia
        | ItemCategory::Bandeira
        | ItemCategory::Imposto
        | ItemCategory::IluminacaoPublica
        | ItemCategory::EncargoAtraso => false,
        ItemCategory::ServicoAdicional => true,
        ItemCategory::Plano | ItemCategory::Tarifa | ItemCategory::Outros => {
            let t = tokens(&item.description);
            let lighting = PUBLIC_LIGHTING_WORDS.iter().any(|w| has_word(&t, w));
            !lighting && EXTRA_KEYWORDS.iter().any(|k| has_word(&t, k))
        }
    }
}

// ---------- ENE-08 ----------

/// ENE-08: soma dos itens diferente do total (igual à TEL-07).
pub(crate) fn ene08(bill: &ExtractedBill, _answers: &Answers) -> Output {
    sum_mismatch(bill)
}

#[cfg(test)]
mod tests;
