use super::*;
use crate::testutil::*;
use humanobill_core::{
    Answer, BillItem, ItemCategory as C, QuestionKind, ReadingType, Severity, TariffFlag as F,
};

fn ans(pairs: &[(&str, Answer)]) -> Answers {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

fn sev_refs(out: &Output) -> Vec<(Severity, Vec<String>, i64)> {
    out.findings
        .iter()
        .map(|d| (d.severity, d.item_refs.clone(), d.amount_cents))
        .collect()
}

fn refs(ids: &[&str]) -> Vec<String> {
    ids.iter().map(|s| (*s).to_owned()).collect()
}

fn with_items(extra: Vec<BillItem>) -> ExtractedBill {
    let mut items = energy_items();
    items.extend(extra);
    energy_bill(items)
}

// ---------- ENE-01: multa acima de 2% / juros acima de 1% ao mês ----------

fn com_encargos(fine: i64, interest: i64, base: i64, days: u32) -> ExtractedBill {
    let mut b = with_items(vec![
        item("i7", "Multa por atraso", fine, C::EncargoAtraso),
        item("i8", "Juros por atraso", interest, C::EncargoAtraso),
    ]);
    b.late_fees = fees(base, fine, interest, days);
    b
}

#[test]
fn ene01_multa_de_5_por_cento_como_na_energia_2_e_indevido() {
    // Base R$ 172,40: 2% = 344,8 -> 345 centavos; multa R$ 8,62 excede R$ 5,17.
    let out = ene01(&com_encargos(862, 172, 17_240, 30), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i7"]), 517)]
    );
    assert_eq!(
        out.findings[0].original_text.as_deref(),
        Some("MULTA POR ATRASO 862")
    );
}

#[test]
fn ene01_multa_de_exatamente_2_por_cento_nao_acusa() {
    assert!(
        ene01(&com_encargos(200, 0, 10_000, 0), &Answers::new())
            .findings
            .is_empty()
    );
}

#[test]
fn ene01_tolerancia_de_5_centavos_na_multa() {
    assert!(
        ene01(&com_encargos(205, 0, 10_000, 0), &Answers::new())
            .findings
            .is_empty()
    );
    let out = ene01(&com_encargos(206, 0, 10_000, 0), &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Unlawful, refs(&["i7"]), 6)]);
}

#[test]
fn ene01_juros_de_1_por_cento_em_30_dias_nao_acusa() {
    // energia-2: 1% de R$ 172,40 = 172,4 -> 172 centavos cobrados.
    let out = ene01(&com_encargos(0, 172, 17_240, 30), &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

#[test]
fn ene01_juros_pro_rata_die_com_tolerancia() {
    // R$ 100,00 por 15 dias: limite R$ 0,50; folga até R$ 0,55.
    assert!(
        ene01(&com_encargos(0, 55, 10_000, 15), &Answers::new())
            .findings
            .is_empty()
    );
    let out = ene01(&com_encargos(0, 56, 10_000, 15), &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Unlawful, refs(&["i8"]), 6)]);
    assert!(out.findings[0].explanation.contains("15 dias"));
}

#[test]
fn ene01_multa_e_juros_acima_geram_dois_achados() {
    let out = ene01(&com_encargos(500, 300, 10_000, 30), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![
            (Severity::Unlawful, refs(&["i7"]), 300),
            (Severity::Unlawful, refs(&["i8"]), 200),
        ]
    );
}

/// Borda: um único item de encargos (ou nenhum) para multa e juros daria
/// dois achados com o mesmo id; viram um achado só, com os excessos somados.
#[test]
fn ene01_multa_e_juros_no_mesmo_item_viram_um_achado() {
    let mut b = with_items(vec![item("i7", "Encargos", 800, C::EncargoAtraso)]);
    b.late_fees = fees(10_000, 500, 300, 30);
    let out = ene01(&b, &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Unlawful, vec![], 500)]);
    let mut b = with_items(vec![item(
        "i7",
        "Multa e juros de mora",
        800,
        C::EncargoAtraso,
    )]);
    b.late_fees = fees(10_000, 500, 300, 30);
    let out = ene01(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i7"]), 500)]
    );
}

#[test]
fn ene01_sem_encargos_nao_avalia() {
    let b = with_items(vec![item("i7", "Multa por atraso", 900, C::EncargoAtraso)]);
    assert!(ene01(&b, &Answers::new()).findings.is_empty());
    let mut b = with_items(vec![]);
    b.late_fees = fees(0, 900, 900, 30);
    assert!(ene01(&b, &Answers::new()).findings.is_empty());
}

// ---------- ENE-02: consumo atípico ----------

fn com_consumo(kwh: u32, hist: &[u32]) -> ExtractedBill {
    let mut b = energy_bill(energy_items());
    let e = b.energy.as_mut().unwrap();
    e.consumption_kwh = kwh;
    e.history = history(hist);
    b
}

#[test]
fn ene02_consumo_62_por_cento_acima_da_media_e_suspeito() {
    let out = ene02(&com_consumo(324, &[200; 12]), &Answers::new());
    // Valor envolvido: parte da energia acima da média, 16.000 × 124/324.
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1", "i2"]), 6_123)]
    );
    let d = &out.findings[0];
    assert!(d.explanation.contains("324 kWh"), "{}", d.explanation);
    assert!(d.explanation.contains("62%"), "{}", d.explanation);
    assert!(d.explanation.contains("200 kWh"), "{}", d.explanation);
}

#[test]
fn ene02_limiar_de_1_4_vezes_a_media() {
    assert!(
        ene02(&com_consumo(280, &[200; 12]), &Answers::new())
            .findings
            .is_empty()
    );
    assert_eq!(
        ene02(&com_consumo(281, &[200; 12]), &Answers::new())
            .findings
            .len(),
        1
    );
}

#[test]
fn ene02_consumo_normal_nao_acusa() {
    let out = ene02(
        &com_consumo(198, &[190, 185, 210, 220, 205]),
        &Answers::new(),
    );
    assert_eq!(out, Output::default());
}

#[test]
fn ene02_exige_ao_menos_3_meses_de_historico() {
    assert!(
        ene02(&com_consumo(900, &[200, 200]), &Answers::new())
            .findings
            .is_empty()
    );
    assert!(
        ene02(&com_consumo(900, &[]), &Answers::new())
            .findings
            .is_empty()
    );
    assert_eq!(
        ene02(&com_consumo(900, &[200, 200, 200]), &Answers::new())
            .findings
            .len(),
        1
    );
}

#[test]
fn ene02_ignora_o_proprio_mes_de_referencia_no_historico() {
    // Histórico 2026-08 e 2026-09 + o próprio 2026-10 (900): só 2 meses válidos.
    let mut b = com_consumo(900, &[200, 200]);
    let e = b.energy.as_mut().unwrap();
    e.history.push(humanobill_core::ConsumptionPoint {
        month: "2026-10".into(),
        kwh: 900,
    });
    assert!(ene02(&b, &Answers::new()).findings.is_empty());
}

#[test]
fn ene02_usa_so_os_12_meses_mais_recentes() {
    // 14 meses: os 2 mais antigos (1000 kWh) ficam de fora; média 200.
    let mut hist = vec![1_000, 1_000];
    hist.extend([200; 12]);
    let out = ene02(&com_consumo(300, &hist), &Answers::new());
    assert_eq!(out.findings.len(), 1);
}

#[test]
fn ene02_media_zero_com_consumo_e_suspeito() {
    let out = ene02(&com_consumo(150, &[0, 0, 0]), &Answers::new());
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].severity, Severity::Suspicious);
    assert_eq!(out.findings[0].amount_cents, 16_000);
}

#[test]
fn ene02_sem_bloco_de_energia_nao_avalia() {
    let mut b = com_consumo(900, &[200; 12]);
    b.energy = None;
    assert_eq!(ene02(&b, &Answers::new()), Output::default());
}

// ---------- ENE-03: leitura não real ----------

fn com_leitura(rt: ReadingType) -> ExtractedBill {
    let mut b = energy_bill(energy_items());
    b.energy.as_mut().unwrap().reading_type = rt;
    b
}

#[test]
fn ene03_leitura_estimada_e_suspeito() {
    let out = ene03(&com_leitura(ReadingType::Estimada), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1", "i2"]), 16_000)]
    );
    assert!(out.findings[0].explanation.contains("estimada"));
}

#[test]
fn ene03_leitura_pela_media_e_suspeito() {
    let out = ene03(&com_leitura(ReadingType::Media), &Answers::new());
    assert_eq!(out.findings.len(), 1);
    assert_eq!(out.findings[0].severity, Severity::Suspicious);
    assert!(out.findings[0].explanation.contains("média"));
}

#[test]
fn ene03_leitura_real_nao_acusa() {
    assert_eq!(
        ene03(&com_leitura(ReadingType::Real), &Answers::new()),
        Output::default()
    );
}

// ---------- ENE-04: ciclo fora de 27 a 33 dias ----------

fn com_ciclo(prev: (i32, u32, u32), curr: (i32, u32, u32)) -> ExtractedBill {
    let mut b = energy_bill(energy_items());
    let e = b.energy.as_mut().unwrap();
    e.reading_prev_date = date(prev.0, prev.1, prev.2);
    e.reading_curr_date = date(curr.0, curr.1, curr.2);
    b
}

#[test]
fn ene04_ciclo_de_27_a_33_dias_nao_acusa_nem_pergunta() {
    for curr in [(2026, 10, 25), (2026, 10, 28), (2026, 10, 31)] {
        // 27, 30 e 33 dias desde 28/09.
        let out = ene04(&com_ciclo((2026, 9, 28), curr), &Answers::new());
        assert_eq!(out, Output::default(), "{curr:?}");
    }
}

#[test]
fn ene04_ciclo_de_26_dias_e_suspeito_sem_valor() {
    let out = ene04(&com_ciclo((2026, 9, 28), (2026, 10, 24)), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1", "i2"]), 0)]
    );
    assert!(out.findings[0].explanation.contains("26 dias"));
}

#[test]
fn ene04_ciclo_de_34_dias_estima_o_excesso() {
    // Acima de 33 dias, proporcionaliza a 33 (art. 285): 16.000 × 1/34.
    let out = ene04(&com_ciclo((2026, 9, 28), (2026, 11, 1)), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1", "i2"]), 470)]
    );
}

#[test]
fn ene04_pergunta_sobre_primeira_conta_ou_mudanca_de_rota() {
    let out = ene04(&com_ciclo((2026, 9, 28), (2026, 11, 10)), &Answers::new());
    assert_eq!(out.questions.len(), 1);
    let q = &out.questions[0];
    assert_eq!(q.id, "ENE-04:ciclo");
    assert_eq!(q.rule_id, "ENE-04");
    assert_eq!(q.item_id, None);
    assert_eq!(q.kind, QuestionKind::YesNo);
}

#[test]
fn ene04_primeira_conta_ou_mudanca_de_rota_aceita_15_a_47_dias() {
    let sim = ans(&[("ENE-04:ciclo", Answer::Yes)]);
    // 47 dias (28/09 -> 14/11): aceito com a exceção do § 1º.
    let out = ene04(&com_ciclo((2026, 9, 28), (2026, 11, 14)), &sim);
    assert!(out.findings.is_empty());
    // 48 dias: nem a exceção cobre.
    let out = ene04(&com_ciclo((2026, 9, 28), (2026, 11, 15)), &sim);
    assert_eq!(out.findings.len(), 1);
    // 15 dias aceito, 14 não.
    assert!(
        ene04(&com_ciclo((2026, 10, 1), (2026, 10, 16)), &sim)
            .findings
            .is_empty()
    );
    assert_eq!(
        ene04(&com_ciclo((2026, 10, 1), (2026, 10, 15)), &sim)
            .findings
            .len(),
        1
    );
    // "Não" mantém o suspeito.
    let nao = ans(&[("ENE-04:ciclo", Answer::No)]);
    assert_eq!(
        ene04(&com_ciclo((2026, 9, 28), (2026, 11, 14)), &nao)
            .findings
            .len(),
        1
    );
}

#[test]
fn ene04_datas_invertidas_ou_iguais_nao_avalia() {
    for curr in [(2026, 9, 1), (2026, 9, 28)] {
        assert_eq!(
            ene04(&com_ciclo((2026, 9, 28), curr), &Answers::new()),
            Output::default()
        );
    }
}

// ---------- ENE-05: bandeira tarifária ----------

/// P08: `bandeiras.json` (gerado do dado aberto da ANEEL) tem, para cada mês
/// de `bandeiras-oficiais.md` (notícias da ANEEL), a mesma cor.
#[test]
fn ene05_tabela_embutida_confere_com_bandeiras_oficiais() {
    let md = include_str!("../../../../fixtures/tariffs/bandeiras-oficiais.md");
    let mut meses = 0;
    for linha in md.lines().filter(|l| l.starts_with("| 20")) {
        let cols: Vec<&str> = linha.split('|').map(str::trim).collect();
        let (mes, cor) = (cols[1], cols[2]);
        let esperado = parse_flag(cor).unwrap_or_else(|| panic!("cor ilegível: {cor}"));
        assert_eq!(flag_table().get(mes), Some(&esperado), "{mes}");
        meses += 1;
    }
    // out/2025 a nov/2026.
    assert_eq!(meses, 14);
    assert!(flag_table().len() >= meses);
}

#[test]
fn ene05_le_a_bandeira_do_texto_do_item() {
    for (txt, f) in [
        ("Bandeira tarifária vermelha patamar 1", Some(F::Vermelha1)),
        ("ADIC BANDEIRA VERMELHA P1 205 KWH 0,91", Some(F::Vermelha1)),
        ("Bandeira Vermelha 2", Some(F::Vermelha2)),
        ("BAND. VERMELHA PATAMAR II", Some(F::Vermelha2)),
        ("Adicional bandeira amarela", Some(F::Amarela)),
        ("Bandeira verde", Some(F::Verde)),
        ("Bandeira escassez hídrica", Some(F::Escassez)),
        ("Bandeira vermelha 1,00", None),
        ("Adicional bandeira", None),
    ] {
        assert_eq!(parse_flag(txt), f, "{txt}");
    }
}

fn com_bandeira(
    prev: (i32, u32, u32),
    curr: (i32, u32, u32),
    flag: Option<F>,
    item_desc: Option<&str>,
) -> ExtractedBill {
    let mut items = energy_items();
    if let Some(d) = item_desc {
        items.push(item("i4", d, 91, C::Bandeira));
    }
    let mut b = com_ciclo(prev, curr);
    b.items = items;
    b.total_cents = b.items.iter().map(|i| i.amount_cents).sum();
    b.energy.as_mut().unwrap().tariff_flag = flag;
    b
}

#[test]
fn ene05_vermelha_em_ciclo_de_setembro_a_outubro_e_suspeito() {
    // energia-3: setembro amarela, outubro verde; vermelha 1 não é nenhuma.
    let b = com_bandeira(
        (2026, 9, 29),
        (2026, 10, 29),
        Some(F::Vermelha1),
        Some("Bandeira tarifária vermelha patamar 1"),
    );
    let out = ene05(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i4"]), 91)]
    );
    let e = &out.findings[0].explanation;
    assert!(e.contains("vermelha patamar 1"), "{e}");
    assert!(e.contains("amarela ou verde"), "{e}");
}

#[test]
fn ene05_aceita_bandeira_de_qualquer_mes_do_ciclo() {
    for flag in [F::Amarela, F::Verde] {
        let b = com_bandeira((2026, 9, 29), (2026, 10, 29), Some(flag), None);
        assert_eq!(ene05(&b, &Answers::new()), Output::default(), "{flag:?}");
    }
}

#[test]
fn ene05_ciclo_so_de_outubro_cobrando_amarela_e_suspeito() {
    let b = com_bandeira(
        (2026, 10, 1),
        (2026, 10, 30),
        Some(F::Amarela),
        Some("Adicional bandeira amarela"),
    );
    let out = ene05(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i4"]), 91)]
    );
}

#[test]
fn ene05_so_a_bandeira_declarada_sem_item_acusa_sem_referencia() {
    let b = com_bandeira((2026, 10, 1), (2026, 10, 30), Some(F::Vermelha2), None);
    let out = ene05(&b, &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Suspicious, vec![], 0)]);
}

#[test]
fn ene05_item_sem_cor_usa_a_bandeira_declarada() {
    let b = com_bandeira(
        (2026, 10, 1),
        (2026, 10, 30),
        Some(F::Vermelha1),
        Some("Adicional bandeira"),
    );
    let out = ene05(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i4"]), 91)]
    );
    // Sem cor no item nem bandeira declarada: nada a comparar.
    let b = com_bandeira(
        (2026, 10, 1),
        (2026, 10, 30),
        None,
        Some("Adicional bandeira"),
    );
    assert_eq!(ene05(&b, &Answers::new()), Output::default());
}

/// Com item de bandeira, vale a cor do item (é onde está o dinheiro); a bandeira
/// declarada no cabeçalho só entra quando não há item ou o item não diz a cor.
#[test]
fn ene05_cor_do_item_prevalece_sobre_a_declarada() {
    let b = com_bandeira(
        (2026, 9, 29),
        (2026, 10, 29),
        Some(F::Vermelha1),
        Some("Adicional bandeira amarela"),
    );
    assert_eq!(ene05(&b, &Answers::new()), Output::default());
}

#[test]
fn ene05_mes_fora_da_tabela_nao_avalia() {
    // Mês ainda não anunciado (a tabela é regerada todo mês).
    let b = com_bandeira(
        (2099, 11, 28),
        (2099, 12, 28),
        Some(F::Vermelha2),
        Some("Bandeira vermelha patamar 2"),
    );
    assert_eq!(ene05(&b, &Answers::new()), Output::default());
}

/// Borda: ciclo longo tocando 4 meses com 4 cores diferentes (out/2025 a jan/2026
/// têm vermelha 1, amarela e verde); a explicação continua com até 25 palavras.
#[test]
fn ene05_explicacao_curta_mesmo_com_muitas_bandeiras() {
    let b = com_bandeira((2025, 10, 1), (2026, 1, 20), Some(F::Escassez), None);
    let out = ene05(&b, &Answers::new());
    assert_eq!(out.findings.len(), 1);
    let e = &out.findings[0].explanation;
    assert!(e.contains("vermelha patamar 1, amarela ou verde"), "{e}");
    assert!(e.split_whitespace().count() <= 25, "{e}");
}

#[test]
fn ene05_nunca_pretende_indevido() {
    let b = com_bandeira((2026, 10, 1), (2026, 10, 30), Some(F::Escassez), None);
    for d in ene05(&b, &Answers::new()).findings {
        assert_eq!(d.severity, Severity::Suspicious);
    }
}

// ---------- ENE-06: tarifa acima da homologada ----------

/// Tabela fictícia: reajuste em 01/10/2026 (TUSD 500 -> 600 R$/MWh, TE 300).
const TARIFAS_TESTE: &str = r#"{
        "distribuidoras": [{
            "sigla": "FORCA-T",
            "cnpj": "00000000000000",
            "nomes": ["Força Teste", "Força Teste Distribuição S.A."],
            "vigencias": [
                {"inicio": "2026-01-01", "fim": "2026-09-30",
                 "tusd_rs_mwh": 500.0, "te_rs_mwh": 300.0, "resolucao": "REH teste 1"},
                {"inicio": "2026-10-01", "fim": "2027-09-30",
                 "tusd_rs_mwh": 600.0, "te_rs_mwh": 300.0, "resolucao": "REH teste 2"}
            ]
        }]
    }"#;

/// 200 kWh, TUSD e TE nos valores dados, ICMS à parte, ciclo de `prev` a `curr`.
fn com_tarifa(
    provider: &str,
    tusd: i64,
    te: i64,
    prev: (i32, u32, u32),
    curr: (i32, u32, u32),
) -> ExtractedBill {
    let mut b = com_ciclo(prev, curr);
    b.provider_name = provider.into();
    b.items = vec![
        item("i1", "Uso da rede (TUSD) 200 kWh", tusd, C::Energia),
        item("i2", "Energia consumida (TE) 200 kWh", te, C::Energia),
        item("i3", "ICMS 18%", 3_000, C::Imposto),
    ];
    b.total_cents = b.items.iter().map(|i| i.amount_cents).sum();
    b
}

fn ene06_teste(b: &ExtractedBill) -> Output {
    ene06_with(&parse_tariffs(TARIFAS_TESTE), b)
}

const OUT: (i32, u32, u32) = (2026, 10, 1);
const OUT_FIM: (i32, u32, u32) = (2026, 10, 31);

#[test]
fn ene06_tusd_acima_da_homologada_e_suspeito() {
    // Homologada: 600 R$/MWh × 200 kWh = R$ 120,00; cobrado R$ 130,00.
    let b = com_tarifa("Força Teste", 13_000, 6_000, OUT, OUT_FIM);
    let out = ene06_teste(&b);
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1"]), 1_000)]
    );
    let e = &out.findings[0].explanation;
    assert!(e.contains("R$ 0,6500"), "{e}");
    assert!(e.contains("R$ 0,6000"), "{e}");
    assert!(e.contains("TUSD"), "{e}");
    assert!(e.contains("Força Teste"), "{e}");
}

#[test]
fn ene06_tarifa_igual_ou_abaixo_da_homologada_nao_acusa() {
    for (tusd, te) in [(12_000, 6_000), (11_000, 5_500)] {
        let b = com_tarifa("Força Teste", tusd, te, OUT, OUT_FIM);
        assert_eq!(ene06_teste(&b), Output::default(), "{tusd} {te}");
    }
}

/// Borda: tolerância de 2% (R$ 120,00 -> até R$ 122,40 não acusa).
#[test]
fn ene06_tolerancia_de_2_por_cento() {
    let b = com_tarifa("Força Teste", 12_240, 6_120, OUT, OUT_FIM);
    assert_eq!(ene06_teste(&b), Output::default());
    let b = com_tarifa("Força Teste", 12_241, 6_121, OUT, OUT_FIM);
    assert_eq!(
        sev_refs(&ene06_teste(&b)),
        vec![
            (Severity::Suspicious, refs(&["i1"]), 241),
            (Severity::Suspicious, refs(&["i2"]), 121),
        ]
    );
}

/// REN 1000 art. 173, § 2º: reajuste no meio do ciclo usa a tarifa proporcional.
/// 15 dias a 500 e 15 a 600: média 550, R$ 110,00. Cobrar R$ 115,00 acusa,
/// mesmo abaixo da tarifa nova (R$ 120,00).
#[test]
fn ene06_reajuste_no_ciclo_usa_tarifa_proporcional() {
    let b = com_tarifa("Força Teste", 11_500, 6_000, (2026, 9, 16), (2026, 10, 16));
    assert_eq!(
        sev_refs(&ene06_teste(&b)),
        vec![(Severity::Suspicious, refs(&["i1"]), 500)]
    );
    let b = com_tarifa("Força Teste", 11_000, 6_000, (2026, 9, 16), (2026, 10, 16));
    assert_eq!(ene06_teste(&b), Output::default());
}

#[test]
fn ene06_nome_da_distribuidora_normalizado() {
    for nome in [
        "FORÇA TESTE",
        "Força Teste Distribuição S/A",
        "forca  teste",
    ] {
        let b = com_tarifa(nome, 13_000, 6_000, OUT, OUT_FIM);
        assert_eq!(ene06_teste(&b).findings.len(), 1, "{nome}");
    }
    // Parecido não basta: a comparação é do nome inteiro.
    for nome in ["Força", "Força Teste Norte", "Luzia Energia"] {
        let b = com_tarifa(nome, 13_000, 6_000, OUT, OUT_FIM);
        assert_eq!(ene06_teste(&b), Output::default(), "{nome}");
    }
}

#[test]
fn ene06_sem_vigencia_que_cubra_o_ciclo_nao_avalia() {
    // Começa antes da primeira vigência da tabela.
    let b = com_tarifa("Força Teste", 50_000, 50_000, (2025, 12, 15), (2026, 1, 14));
    assert_eq!(ene06_teste(&b), Output::default());
}

/// Sem imposto destacado, o preço da linha pode já incluir tributos: não compara.
#[test]
fn ene06_sem_imposto_destacado_nao_avalia() {
    let mut b = com_tarifa("Força Teste", 13_000, 6_000, OUT, OUT_FIM);
    b.items.retain(|i| i.category != C::Imposto);
    assert_eq!(ene06_teste(&b), Output::default());
}

/// Tarifa branca (postos horários) não é a convencional da tabela.
#[test]
fn ene06_tarifa_branca_nao_avalia() {
    let mut b = com_tarifa("Força Teste", 13_000, 6_000, OUT, OUT_FIM);
    b.items[0].description = "TUSD ponta 40 kWh".into();
    assert_eq!(ene06_teste(&b), Output::default());
}

#[test]
fn ene06_linha_unica_de_te_mais_tusd_compara_a_soma() {
    let mut b = com_tarifa("Força Teste", 0, 0, OUT, OUT_FIM);
    b.items = vec![
        item("i1", "Consumo TE + TUSD 200 kWh", 19_000, C::Energia),
        item("i3", "ICMS 18%", 3_000, C::Imposto),
    ];
    // Homologada: (600 + 300) × 0,2 = R$ 180,00.
    assert_eq!(
        sev_refs(&ene06_teste(&b)),
        vec![(Severity::Suspicious, refs(&["i1"]), 1_000)]
    );
}

#[test]
fn ene06_demo_luzia_energia_nunca_avalia() {
    for f in ["energia-1", "energia-2", "energia-3"] {
        let path = format!(
            "{}/../../fixtures/extracted/{f}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        let b: ExtractedBill =
            serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(ene06(&b, &Answers::new()), Output::default(), "{f}");
    }
}

#[test]
fn ene06_sem_bloco_de_energia_ou_sem_consumo_nao_avalia() {
    let mut b = com_tarifa("Força Teste", 13_000, 6_000, OUT, OUT_FIM);
    b.energy.as_mut().unwrap().consumption_kwh = 0;
    assert_eq!(ene06_teste(&b), Output::default());
    b.energy = None;
    assert_eq!(ene06_teste(&b), Output::default());
}

/// A tabela embutida (dado aberto da ANEEL) é válida: 5 distribuidoras, nomes,
/// vigências em ordem e tarifas positivas.
#[test]
fn ene06_tabela_embutida_e_valida() {
    let t = tariff_table();
    assert_eq!(t.len(), 5);
    for d in t {
        assert!(!d.name.is_empty() && !d.keys.is_empty(), "{d:?}");
        assert!(!d.validities.is_empty(), "{}", d.name);
        for v in &d.validities {
            assert!(
                v.start <= v.end && v.tusd > 0 && v.te > 0,
                "{}: {v:?}",
                d.name
            );
        }
        for w in d.validities.windows(2) {
            assert!(w[0].end < w[1].start, "{}", d.name);
        }
    }
    // Valor conferido no CSV da ANEEL (REH 3.589/2026, Cemig, B1 residencial).
    let cemig = t.iter().find(|d| d.name == "Cemig").unwrap();
    let v = cemig
        .validities
        .iter()
        .find(|v| v.start == date(2026, 5, 28))
        .unwrap();
    assert_eq!((v.tusd, v.te), (59_308, 31_021));
}

// ---------- ENE-07: itens que não são energia ----------

fn seguro() -> BillItem {
    item("i6", "Seguro Residencial Luzia", 1_290, C::ServicoAdicional)
}

#[test]
fn ene07_servico_adicional_sem_resposta_e_suspeito() {
    let out = ene07(&with_items(vec![seguro()]), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i6"]), 1_290)]
    );
    assert_eq!(
        out.findings[0].original_text.as_deref(),
        Some("SEGURO RESIDENCIAL LUZIA 1290")
    );
}

#[test]
fn ene07_gera_pergunta_por_item() {
    let out = ene07(&with_items(vec![seguro()]), &Answers::new());
    assert_eq!(out.questions.len(), 1);
    let q = &out.questions[0];
    assert_eq!(q.id, "ENE-07:i6");
    assert_eq!(q.rule_id, "ENE-07");
    assert_eq!(q.item_id.as_deref(), Some("i6"));
    assert_eq!(
        q.text,
        "Você autorizou Seguro Residencial Luzia na sua conta de luz?"
    );
    assert_eq!(q.kind, QuestionKind::YesNo);
}

#[test]
fn ene07_nao_autorizei_pretende_indevido() {
    let out = ene07(
        &with_items(vec![seguro()]),
        &ans(&[("ENE-07:i6", Answer::No)]),
    );
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i6"]), 1_290)]
    );
}

#[test]
fn ene07_autorizei_e_ok() {
    let out = ene07(
        &with_items(vec![seguro()]),
        &ans(&[("ENE-07:i6", Answer::Yes)]),
    );
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i6"]), 1_290)]);
}

#[test]
fn ene07_resposta_de_tipo_errado_conta_como_sem_resposta() {
    let out = ene07(
        &with_items(vec![seguro()]),
        &ans(&[("ENE-07:i6", Answer::Amount(1))]),
    );
    assert_eq!(out.findings[0].severity, Severity::Suspicious);
}

#[test]
fn ene07_palavra_chave_em_item_outros() {
    for desc in [
        "Doação Hospital Esperança",
        "DOAÇÕES",
        "Assinatura Revista Casa",
        "Clube de Vantagens Luzia",
        "Contribuição Associação Amigos",
        "Contribuições voluntárias",
        "Assistência 24h",
        "Proteção elétrica",
        "Título de capitalização",
    ] {
        let out = ene07(
            &with_items(vec![item("i9", desc, 500, C::Outros)]),
            &Answers::new(),
        );
        assert_eq!(
            sev_refs(&out),
            vec![(Severity::Suspicious, refs(&["i9"]), 500)],
            "{desc}"
        );
    }
}

#[test]
fn ene07_ignora_energia_bandeira_imposto_iluminacao_e_encargo() {
    let b = with_items(vec![
        item("i4", "Bandeira amarela", 300, C::Bandeira),
        item(
            "i5",
            "Contribuição de iluminação pública",
            1_430,
            C::IluminacaoPublica,
        ),
        item("i6", "Multa seguro atraso", 100, C::EncargoAtraso),
        item("i7", "Seguro (imposto)", 100, C::Imposto),
        // IA classificou a CIP como "outros": continua não sendo extra.
        item("i8", "Contribuição Ilum. Pública (CIP)", 1_430, C::Outros),
        item("i9", "COSIP contribuição municipal", 1_430, C::Outros),
        item("i10", "Ajuste de faturamento", 100, C::Outros),
    ]);
    let out = ene07(&b, &Answers::new());
    assert_eq!(out, Output::default());
}

// ---------- ENE-08: soma não bate ----------

#[test]
fn ene08_soma_diferente_do_total_e_suspeito() {
    let mut b = energy_bill(energy_items());
    b.total_cents += 100;
    let out = ene08(&b, &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Suspicious, vec![], 100)]);
}

#[test]
fn ene08_tolerancia_de_5_centavos() {
    let mut b = energy_bill(energy_items());
    b.total_cents += 5;
    assert!(ene08(&b, &Answers::new()).findings.is_empty());
    b.total_cents += 1;
    assert_eq!(ene08(&b, &Answers::new()).findings.len(), 1);
}

#[test]
fn ene08_soma_igual_ao_total_nao_marca() {
    assert_eq!(
        ene08(&energy_bill(energy_items()), &Answers::new()),
        Output::default()
    );
}

#[test]
fn ene05_bandeira_mais_barata_que_a_vigente_nao_acusa() {
    let mut b: ExtractedBill = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/extracted/energia-3.json"
    )))
    .unwrap();
    // Ciclo todo em agosto de 2026 (amarela); a conta cobra verde (mais barata).
    if let Some(e) = b.energy.as_mut() {
        e.tariff_flag = Some(TariffFlag::Verde);
        e.reading_prev_date = chrono::NaiveDate::from_ymd_opt(2026, 8, 1).unwrap();
        e.reading_curr_date = chrono::NaiveDate::from_ymd_opt(2026, 8, 31).unwrap();
    }
    b.items
        .retain(|i| i.category != humanobill_core::ItemCategory::Bandeira);
    b.total_cents = b.items.iter().map(|i| i.amount_cents).sum();
    assert!(ene05(&b, &Answers::new()).findings.is_empty());
    // Contraprova: no mesmo ciclo, cobrar vermelha 1 (mais cara) acusa.
    if let Some(e) = b.energy.as_mut() {
        e.tariff_flag = Some(TariffFlag::Vermelha1);
    }
    assert_eq!(ene05(&b, &Answers::new()).findings.len(), 1);
}
