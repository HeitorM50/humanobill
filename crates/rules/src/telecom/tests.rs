use super::*;
use crate::testutil::*;
use humanobill_core::{Answer, ItemCategory as C, Period, QuestionKind, Severity};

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

fn plano() -> humanobill_core::BillItem {
    item("i1", "Plano Vivaz Controle 20GB", 9_990, C::Plano)
}

// ---------- TEL-01: serviço adicional ----------

#[test]
fn tel01_sva_por_categoria_sem_resposta_e_suspeito() {
    let b = bill(vec![
        plano(),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
    ]);
    let out = tel01(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i2"]), 1_290)]
    );
    let d = &out.findings[0];
    assert_eq!(d.original_text.as_deref(), Some("CLUBE VIVAZ MÚSICA 1290"));
    assert_eq!(d.page, Some(1));
}

#[test]
fn tel01_sva_por_palavra_chave_mesmo_em_outros() {
    for desc in [
        "Proteção de Tela",
        "PACOTE JOGOS",
        "Antivírus Mobile",
        "Banca Digital",
        "Backup na nuvem",
        "Vivaz Cloud 50GB",
        "Assistência 24h",
        "Seguros Diversos",
        "Conteúdo Kids",
    ] {
        let b = bill(vec![plano(), item("i2", desc, 500, C::Outros)]);
        let out = tel01(&b, &Answers::new());
        assert_eq!(
            sev_refs(&out),
            vec![(Severity::Suspicious, refs(&["i2"]), 500)],
            "{desc}"
        );
    }
}

#[test]
fn tel01_nao_marca_item_comum() {
    let b = bill(vec![
        plano(),
        item("i2", "Parcela do aparelho 3/12", 5_000, C::Outros),
        item("i3", "Tarifa bancária", 200, C::Outros),
        item("i4", "Segurança da rede", 100, C::Outros),
    ]);
    let out = tel01(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.questions.is_empty());
}

#[test]
fn tel01_ignora_plano_imposto_e_encargo() {
    let b = bill(vec![
        item("i1", "Plano Vivaz com Clube Música", 9_990, C::Plano),
        item("i2", "Seguro obrigatório (imposto)", 100, C::Imposto),
        item("i3", "Multa seguro atraso", 100, C::EncargoAtraso),
    ]);
    let out = tel01(&b, &Answers::new());
    assert!(out.findings.is_empty());
    assert!(out.questions.is_empty());
}

#[test]
fn tel01_gera_pergunta_por_item() {
    let b = bill(vec![
        plano(),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
    ]);
    for answers in [Answers::new(), ans(&[("TEL-01:i2", Answer::No)])] {
        let out = tel01(&b, &answers);
        assert_eq!(out.questions.len(), 1);
        let q = &out.questions[0];
        assert_eq!(q.id, "TEL-01:i2");
        assert_eq!(q.rule_id, "TEL-01");
        assert_eq!(q.item_id.as_deref(), Some("i2"));
        assert_eq!(q.text, "Você contratou Clube Vivaz Música?");
        assert_eq!(q.kind, QuestionKind::YesNo);
    }
}

#[test]
fn tel01_resposta_nao_pretende_indevido() {
    let b = bill(vec![
        plano(),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
    ]);
    let out = tel01(&b, &ans(&[("TEL-01:i2", Answer::No)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i2"]), 1_290)]
    );
}

#[test]
fn tel01_resposta_sim_e_ok() {
    let b = bill(vec![
        plano(),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
    ]);
    let out = tel01(&b, &ans(&[("TEL-01:i2", Answer::Yes)]));
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i2"]), 1_290)]);
}

#[test]
fn tel01_resposta_de_tipo_errado_conta_como_sem_resposta() {
    let b = bill(vec![
        plano(),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
    ]);
    let out = tel01(&b, &ans(&[("TEL-01:i2", Answer::Amount(1))]));
    assert_eq!(out.findings[0].severity, Severity::Suspicious);
}

// ---------- TEL-02: cobrança duplicada ----------

#[test]
fn tel02_duplicado_mesmo_valor_e_suspeito() {
    let b = bill(vec![
        plano(),
        item("i2", "Seguro Tela", 990, C::ServicoAdicional),
        item("i3", "Seguro Tela", 990, C::ServicoAdicional),
    ]);
    let out = tel02(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i2", "i3"]), 990)]
    );
}

#[test]
fn tel02_triplicado_soma_so_as_copias_excedentes() {
    let b = bill(vec![
        item("i1", "Seguro Tela", 990, C::ServicoAdicional),
        item("i2", "Seguro Tela", 990, C::ServicoAdicional),
        item("i3", "Seguro Tela", 990, C::ServicoAdicional),
    ]);
    let out = tel02(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1", "i2", "i3"]), 1_980)]
    );
}

#[test]
fn tel02_compara_descricao_normalizada() {
    let b = bill(vec![
        item("i1", "Seguro Tela", 990, C::ServicoAdicional),
        item("i2", "SEGURO  TELA.", 990, C::ServicoAdicional),
    ]);
    let out = tel02(&b, &Answers::new());
    assert_eq!(out.findings.len(), 1);
}

#[test]
fn tel02_valor_diferente_nao_e_duplicado() {
    let b = bill(vec![
        item("i1", "Seguro Tela", 990, C::ServicoAdicional),
        item("i2", "Seguro Tela", 991, C::ServicoAdicional),
    ]);
    assert!(tel02(&b, &Answers::new()).findings.is_empty());
}

#[test]
fn tel02_periodos_diferentes_nao_sao_duplicados() {
    let mut a = item("i1", "Seguro Tela", 990, C::ServicoAdicional);
    let mut c = item("i2", "Seguro Tela", 990, C::ServicoAdicional);
    a.period = Some(Period {
        start: date(2026, 9, 1),
        end: date(2026, 9, 30),
    });
    c.period = Some(Period {
        start: date(2026, 10, 1),
        end: date(2026, 10, 31),
    });
    assert!(
        tel02(&bill(vec![a, c]), &Answers::new())
            .findings
            .is_empty()
    );
}

#[test]
fn tel02_ignora_itens_sem_valor_positivo() {
    let b = bill(vec![
        item("i1", "Desconto fidelidade", -500, C::Outros),
        item("i2", "Desconto fidelidade", -500, C::Outros),
    ]);
    assert!(tel02(&b, &Answers::new()).findings.is_empty());
}

// ---------- TEL-03: multa acima de 2% ----------

fn com_encargos(fine: i64, interest: i64, base: i64, days: u32) -> ExtractedBill {
    let mut b = bill(vec![
        plano(),
        item("i2", "Multa por atraso", fine, C::EncargoAtraso),
        item("i3", "Juros de mora", interest, C::EncargoAtraso),
    ]);
    b.late_fees = fees(base, fine, interest, days);
    b
}

#[test]
fn tel03_multa_de_5_por_cento_sobre_100_reais_excede_3_reais() {
    let out = tel03(&com_encargos(500, 0, 10_000, 0), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i2"]), 300)]
    );
    assert_eq!(
        out.findings[0].original_text.as_deref(),
        Some("MULTA POR ATRASO 500")
    );
}

#[test]
fn tel03_multa_de_exatamente_2_por_cento_nao_acusa() {
    assert!(
        tel03(&com_encargos(200, 0, 10_000, 0), &Answers::new())
            .findings
            .is_empty()
    );
}

#[test]
fn tel03_tolerancia_de_1_centavo_no_arredondamento() {
    // 2% de R$ 119,90 = 239,8 centavos -> arredonda para 240.
    assert!(
        tel03(&com_encargos(241, 0, 11_990, 0), &Answers::new())
            .findings
            .is_empty()
    );
    let out = tel03(&com_encargos(242, 0, 11_990, 0), &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Unlawful, refs(&["i2"]), 2)]);
}

#[test]
fn tel03_sem_encargos_nao_avalia() {
    let b = bill(vec![
        plano(),
        item("i2", "Multa por atraso", 900, C::EncargoAtraso),
    ]);
    assert!(tel03(&b, &Answers::new()).findings.is_empty());
}

#[test]
fn tel03_sem_item_de_multa_acusa_sem_referencia() {
    let mut b = bill(vec![plano(), item("i2", "Encargos", 900, C::EncargoAtraso)]);
    b.late_fees = fees(10_000, 900, 0, 0);
    let out = tel03(&b, &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Unlawful, vec![], 700)]);
    assert_eq!(out.findings[0].original_text, None);
}

// ---------- TEL-04: juros acima de 1% ao mês ----------

#[test]
fn tel04_juros_de_3_por_cento_em_30_dias() {
    // Base R$ 119,90, 30 dias: permitido 1% = 119,9 -> 120 centavos.
    let out = tel04(&com_encargos(0, 360, 11_990, 30), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i3"]), 240)]
    );
}

#[test]
fn tel04_juros_pro_rata_dentro_do_limite_nao_acusa() {
    // R$ 100,00 por 15 dias: limite R$ 0,50.
    assert!(
        tel04(&com_encargos(0, 50, 10_000, 15), &Answers::new())
            .findings
            .is_empty()
    );
    assert!(
        tel04(&com_encargos(0, 51, 10_000, 15), &Answers::new())
            .findings
            .is_empty()
    );
    let out = tel04(&com_encargos(0, 52, 10_000, 15), &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Unlawful, refs(&["i3"]), 2)]);
}

#[test]
fn tel04_sem_encargos_nao_avalia() {
    let b = bill(vec![
        plano(),
        item("i3", "Juros de mora", 900, C::EncargoAtraso),
    ]);
    assert!(tel04(&b, &Answers::new()).findings.is_empty());
}

// ---------- TEL-05: mensalidade acima do plano ----------

#[test]
fn tel05_sem_resposta_so_pergunta() {
    let out = tel05(&bill(vec![plano()]), &Answers::new());
    assert!(out.findings.is_empty());
    assert_eq!(out.questions.len(), 1);
    let q = &out.questions[0];
    assert_eq!(q.id, "TEL-05:plano");
    assert_eq!(q.text, "Quanto custa o seu plano contratado?");
    assert_eq!(q.kind, QuestionKind::Amount);
    assert_eq!(q.item_id, None);
}

#[test]
fn tel05_mensalidade_acima_do_plano_e_suspeito() {
    let out = tel05(
        &bill(vec![plano()]),
        &ans(&[("TEL-05:plano", Answer::Amount(8_990))]),
    );
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1"]), 1_000)]
    );
    assert_eq!(
        out.questions.len(),
        1,
        "pergunta continua disponível para mudar a resposta"
    );
}

#[test]
fn tel05_mensalidade_igual_ao_plano_e_ok() {
    let out = tel05(
        &bill(vec![plano()]),
        &ans(&[("TEL-05:plano", Answer::Amount(9_990))]),
    );
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i1"]), 0)]);
}

#[test]
fn tel05_tolerancia_de_1_centavo() {
    let out = tel05(
        &bill(vec![plano()]),
        &ans(&[("TEL-05:plano", Answer::Amount(9_989))]),
    );
    assert_eq!(out.findings[0].severity, Severity::Ok);
    let out = tel05(
        &bill(vec![plano()]),
        &ans(&[("TEL-05:plano", Answer::Amount(9_988))]),
    );
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1"]), 2)]
    );
}

#[test]
fn tel05_soma_todos_os_itens_de_plano() {
    let b = bill(vec![
        plano(),
        item("i2", "Plano adicional TV", 2_000, C::Plano),
    ]);
    let out = tel05(&b, &ans(&[("TEL-05:plano", Answer::Amount(9_990))]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1", "i2"]), 2_000)]
    );
}

#[test]
fn tel05_sem_item_de_plano_nao_pergunta() {
    let b = bill(vec![item("i1", "Parcela do aparelho", 5_000, C::Outros)]);
    let out = tel05(&b, &ans(&[("TEL-05:plano", Answer::Amount(1))]));
    assert_eq!(out, Output::default());
}

// ---------- TEL-06: cobrança após cancelamento ----------

#[test]
fn tel06_fatura_depois_do_cancelamento_pretende_indevido() {
    let b = bill(vec![
        plano(),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
        item("i3", "Parcela do aparelho", 5_000, C::Outros),
    ]);
    let out = tel06(
        &b,
        &ans(&[("TEL-06:cancelamento", Answer::Date(date(2026, 9, 15)))]),
    );
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i1", "i2"]), 11_280)]
    );
}

#[test]
fn tel06_cancelamento_no_mesmo_mes_nao_acusa() {
    let b = bill(vec![plano()]);
    let out = tel06(
        &b,
        &ans(&[("TEL-06:cancelamento", Answer::Date(date(2026, 10, 5)))]),
    );
    assert!(out.findings.is_empty());
    let out = tel06(
        &b,
        &ans(&[("TEL-06:cancelamento", Answer::Date(date(2026, 11, 1)))]),
    );
    assert!(out.findings.is_empty());
}

#[test]
fn tel06_virada_de_ano() {
    let mut b = bill(vec![plano()]);
    b.reference_month = "2027-01".into();
    let out = tel06(
        &b,
        &ans(&[("TEL-06:cancelamento", Answer::Date(date(2026, 12, 20)))]),
    );
    assert_eq!(out.findings.len(), 1);
}

#[test]
fn tel06_sem_resposta_nao_avalia_nem_pergunta() {
    assert_eq!(
        tel06(&bill(vec![plano()]), &Answers::new()),
        Output::default()
    );
}

#[test]
fn tel06_mes_de_referencia_invalido_nao_acusa() {
    let mut b = bill(vec![plano()]);
    b.reference_month = "outubro".into();
    let out = tel06(
        &b,
        &ans(&[("TEL-06:cancelamento", Answer::Date(date(2026, 1, 1)))]),
    );
    assert!(out.findings.is_empty());
}

// ---------- TEL-07: soma não bate ----------

#[test]
fn tel07_soma_diferente_do_total_e_suspeito() {
    let mut b = bill(vec![plano()]);
    b.total_cents = 10_090;
    let out = tel07(&b, &Answers::new());
    assert_eq!(sev_refs(&out), vec![(Severity::Suspicious, vec![], 100)]);
}

#[test]
fn tel07_total_menor_que_a_soma_usa_diferenca_absoluta() {
    let mut b = bill(vec![plano()]);
    b.total_cents = 9_000;
    assert_eq!(tel07(&b, &Answers::new()).findings[0].amount_cents, 990);
}

#[test]
fn tel07_soma_igual_ao_total_nao_marca() {
    let mut b = bill(vec![plano(), item("i2", "ICMS", 100, C::Imposto)]);
    b.total_cents = b.items.iter().map(|i| i.amount_cents).sum();
    assert!(tel07(&b, &Answers::new()).findings.is_empty());
}

#[test]
fn tel07_tolerancia_de_5_centavos() {
    let mut b = bill(vec![plano()]);
    b.total_cents = 9_995;
    assert!(tel07(&b, &Answers::new()).findings.is_empty());
    b.total_cents = 9_996;
    assert_eq!(tel07(&b, &Answers::new()).findings.len(), 1);
}

// ---------- TEL-08: item sem descrição clara ----------

#[test]
fn tel08_descricao_generica_e_suspeito() {
    for desc in [
        "Outros",
        "DIVERSOS",
        "Serviços diversos",
        "Ajuste",
        "Ajustes 09/26",
        "123-456",
        "",
        "  -  ",
    ] {
        let b = bill(vec![plano(), item("i2", desc, 700, C::Outros)]);
        let out = tel08(&b, &Answers::new());
        assert_eq!(
            sev_refs(&out),
            vec![(Severity::Suspicious, refs(&["i2"]), 700)],
            "{desc:?}"
        );
    }
}

#[test]
fn tel08_descricao_clara_nao_marca() {
    let b = bill(vec![
        plano(),
        item("i2", "Parcela do aparelho 3/12", 5_000, C::Outros),
        item("i3", "ICMS", 100, C::Imposto),
        item("i4", "Outros serviços de roaming", 100, C::Outros),
    ]);
    assert!(tel08(&b, &Answers::new()).findings.is_empty());
}

/// Borda: só palavras genéricas + números/conectivos ainda é genérico;
/// uma palavra específica já basta para a descrição ser clara.
#[test]
fn tel08_borda_generico_com_numeros_e_conectivos() {
    for desc in ["Outros 123", "Serviços diversos de 10/2026", "Ajustes"] {
        let b = bill(vec![plano(), item("i2", desc, 100, C::Outros)]);
        assert_eq!(tel08(&b, &Answers::new()).findings.len(), 1, "{desc}");
    }
    for desc in ["Serviço de roaming", "Ajuste de franquia"] {
        let b = bill(vec![plano(), item("i2", desc, 100, C::Outros)]);
        assert!(tel08(&b, &Answers::new()).findings.is_empty(), "{desc}");
    }
}
