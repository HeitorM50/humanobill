use chrono::NaiveDate;
use humanobill_core::{
    BillItem, BillKind, ConsumptionPoint, EnergyData, ExtractedBill, ItemCategory, LateFees,
    ReadingType, TariffFlag,
};

pub fn item(id: &str, description: &str, cents: i64, category: ItemCategory) -> BillItem {
    BillItem {
        id: id.into(),
        description: description.into(),
        amount_cents: cents,
        category,
        period: None,
        original_text: format!("{} {cents}", description.to_uppercase()),
        page: 1,
        plain_explanation: String::new(),
        bbox: None,
    }
}

/// Fatura de telecom com total igual à soma dos itens.
pub fn bill(items: Vec<BillItem>) -> ExtractedBill {
    let total = items.iter().map(|i| i.amount_cents).sum();
    ExtractedBill {
        kind: BillKind::Telecom,
        provider_name: "Vivaz Telecom".into(),
        reference_month: "2026-10".into(),
        due_date: NaiveDate::from_ymd_opt(2026, 11, 10).unwrap(),
        issue_date: None,
        total_cents: total,
        plan_name: None,
        items,
        late_fees: None,
        energy: None,
        extraction_confidence: 0.95,
    }
}

pub fn fees(base: i64, fine: i64, interest: i64, days: u32) -> Option<LateFees> {
    Some(LateFees {
        base_cents: base,
        fine_cents: fine,
        interest_cents: interest,
        days_late: days,
    })
}

pub fn date(y: i32, m: u32, d: u32) -> NaiveDate {
    NaiveDate::from_ymd_opt(y, m, d).unwrap()
}

/// Histórico mensal terminando em 2026-09 (o último valor é 2026-09).
pub fn history(kwh: &[u32]) -> Vec<ConsumptionPoint> {
    let n = kwh.len() as i32;
    kwh.iter()
        .enumerate()
        .map(|(i, &k)| {
            // Mês absoluto: 2026-09 menos (n - 1 - i) meses.
            let abs = 2026 * 12 + 8 - (n - 1 - i as i32);
            ConsumptionPoint {
                month: format!("{}-{:02}", abs / 12, abs % 12 + 1),
                kwh: k,
            }
        })
        .collect()
}

/// Dados de energia "limpos": 200 kWh, leitura real de 28/09 a 28/10/2026
/// (30 dias), bandeira verde e 12 meses de histórico com média 200 kWh.
pub fn energy_data() -> EnergyData {
    EnergyData {
        consumption_kwh: 200,
        reading_type: ReadingType::Real,
        reading_prev_date: date(2026, 9, 28),
        reading_curr_date: date(2026, 10, 28),
        tariff_flag: Some(TariffFlag::Verde),
        history: history(&[200; 12]),
    }
}

/// Fatura de energia (Luzia Energia, ref. 2026-10) com total igual à soma.
pub fn energy_bill(items: Vec<BillItem>) -> ExtractedBill {
    let mut b = bill(items);
    b.kind = BillKind::Energy;
    b.provider_name = "Luzia Energia".into();
    b.energy = Some(energy_data());
    b
}

/// Extrato do Banco Aurora (ref. 2026-10, período até 31/10) com total igual à soma.
pub fn bank_bill(items: Vec<BillItem>) -> ExtractedBill {
    let mut b = bill(items);
    b.kind = BillKind::BankStatement;
    b.provider_name = "Banco Aurora".into();
    b.due_date = date(2026, 10, 31);
    b
}

/// Fatura do Aurora Card (ref. 2026-10) com total igual à soma.
pub fn card_bill(items: Vec<BillItem>) -> ExtractedBill {
    let mut b = bill(items);
    b.kind = BillKind::CardBill;
    b.provider_name = "Aurora Card".into();
    b
}

/// TUSD R$ 92,00 + TE R$ 68,00 (energia) e ICMS R$ 30,00.
pub fn energy_items() -> Vec<BillItem> {
    vec![
        item("i1", "Uso da rede (TUSD)", 9_200, ItemCategory::Energia),
        item("i2", "Energia consumida (TE)", 6_800, ItemCategory::Energia),
        item("i3", "ICMS 18%", 3_000, ItemCategory::Imposto),
    ]
}
