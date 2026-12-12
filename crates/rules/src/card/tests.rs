use super::*;
use crate::testutil::*;
use humanobill_core::{Answer, BillItem, ItemCategory as C, QuestionKind, Severity};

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

fn compras() -> BillItem {
    item("i1", "Compras e lançamentos do período", 118_040, C::Outros)
}

fn anuidade() -> BillItem {
    item("i2", "Anuidade Aurora Card 03/12", 3_200, C::Tarifa)
}

fn seguro() -> BillItem {
    item("i3", "Seguro Perda e Roubo", 990, C::ServicoAdicional)
}

fn manutencao() -> BillItem {
    item("i4", "Tarifa manutenção cartão", 890, C::Tarifa)
}

// ---------- CAR-01: seguro ou serviço no cartão ----------

#[test]
fn car01_seguro_sem_resposta_e_suspeito_com_pergunta() {
    let b = card_bill(vec![compras(), anuidade(), seguro()]);
    let out = car01(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i3"]), 990)]
    );
    let q = &out.questions[0];
    assert_eq!(q.id, "CAR-01:i3");
    assert_eq!(q.rule_id, "CAR-01");
    assert_eq!(q.item_id.as_deref(), Some("i3"));
    assert_eq!(q.text, "Você contratou Seguro Perda e Roubo?");
    assert_eq!(q.kind, QuestionKind::YesNo);
    assert_eq!(
        out.findings[0].original_text.as_deref(),
        Some("SEGURO PERDA E ROUBO 990")
    );
}

#[test]
fn car01_nao_contratei_pretende_indevido_e_contratei_e_ok() {
    let b = card_bill(vec![compras(), seguro()]);
    let out = car01(&b, &ans(&[("CAR-01:i3", Answer::No)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i3"]), 990)]
    );
    let out = car01(&b, &ans(&[("CAR-01:i3", Answer::Yes)]));
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i3"]), 990)]);
    let out = car01(&b, &ans(&[("CAR-01:i3", Answer::Date(date(2026, 1, 1)))]));
    assert_eq!(out.findings[0].severity, Severity::Suspicious);
}

#[test]
fn car01_reconhece_servico_por_palavra_mesmo_como_tarifa_ou_outros() {
    for desc in [
        "Proteção Premiada",
        "AVISO SMS",
        "Mensagem de compra por SMS",
        "Assistência viagem",
        "Clube Aurora Pontos",
        "SEGURO FATURA",
        "Título de capitalização",
    ] {
        for cat in [C::Outros, C::Tarifa] {
            let b = card_bill(vec![compras(), item("i5", desc, 590, cat)]);
            assert_eq!(
                sev_refs(&car01(&b, &Answers::new())),
                vec![(Severity::Suspicious, refs(&["i5"]), 590)],
                "{desc} {cat:?}"
            );
        }
    }
}

#[test]
fn car01_ignora_compras_anuidade_tarifa_encargo_imposto_e_estorno() {
    let b = card_bill(vec![
        compras(),
        anuidade(),
        manutencao(),
        item("i5", "Multa atraso seguro", 300, C::EncargoAtraso),
        item("i6", "IOF seguro viagem", 30, C::Imposto),
        item("i7", "Estorno seguro", -990, C::ServicoAdicional),
        item("i8", "Anuidade com proteção", 3_200, C::Tarifa),
    ]);
    let out = car01(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.questions.is_empty());
}

// ---------- CAR-02: tarifa fora da lista ----------

#[test]
fn car02_tarifa_fora_da_lista_e_suspeita_por_desenho() {
    let b = card_bill(vec![compras(), anuidade(), manutencao()]);
    for answers in [Answers::new(), ans(&[("CAR-02:i4", Answer::No)])] {
        let out = car02(&b, &answers);
        assert_eq!(
            sev_refs(&out),
            vec![(Severity::Suspicious, refs(&["i4"]), 890)]
        );
        assert!(out.questions.is_empty());
    }
}

#[test]
fn car02_aceita_as_tarifas_previstas_para_o_cartao() {
    let b = card_bill(vec![
        compras(),
        anuidade(),
        item("i3", "ANUIDADE DIFERENCIADA", 4_000, C::Tarifa),
        item("i4", "2ª via do cartão", 1_500, C::Tarifa),
        item("i5", "Segunda via cartão", 1_500, C::Tarifa),
        item("i6", "Tarifa saque crédito", 1_200, C::Tarifa),
        item("i7", "RETIRADA-País", 1_200, C::Tarifa),
        item("i8", "Pagamento de contas", 500, C::Tarifa),
        item("i9", "AVAL.EMERG.CRÉDITO", 2_000, C::Tarifa),
        item("i10", "Avaliação emergencial de crédito", 2_000, C::Tarifa),
        item("i11", "Plástico personalizado", 1_000, C::Tarifa),
    ]);
    let out = car02(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

#[test]
fn car02_ignora_servico_da_car01_outros_itens_e_valor_nao_positivo() {
    let b = card_bill(vec![
        compras(),
        seguro(),
        item("i5", "Tarifa aviso SMS", 590, C::Tarifa),
        item("i6", "Estorno tarifa manutenção", -890, C::Tarifa),
        item("i7", "Juros rotativo", 5_000, C::EncargoAtraso),
        item("i8", "IOF", 120, C::Imposto),
    ]);
    let out = car02(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

// ---------- CAR-03: anuidade x oferta ----------

#[test]
fn car03_sem_resposta_so_pergunta() {
    let b = card_bill(vec![compras(), anuidade()]);
    let out = car03(&b, &Answers::new());
    assert!(out.findings.is_empty());
    assert_eq!(out.questions.len(), 1);
    let q = &out.questions[0];
    assert_eq!(q.id, "CAR-03:anuidade");
    assert_eq!(q.rule_id, "CAR-03");
    assert_eq!(q.item_id, None);
    assert_eq!(q.text, "O cartão foi oferecido a você sem anuidade?");
    assert_eq!(q.kind, QuestionKind::YesNo);
}

#[test]
fn car03_oferta_sem_anuidade_e_suspeita_e_sem_promessa_e_ok() {
    let b = card_bill(vec![
        compras(),
        anuidade(),
        item("i5", "Anuidade adicional", 1_000, C::Tarifa),
    ]);
    let out = car03(&b, &ans(&[("CAR-03:anuidade", Answer::Yes)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i2", "i5"]), 4_200)]
    );
    let out = car03(&b, &ans(&[("CAR-03:anuidade", Answer::No)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Ok, refs(&["i2", "i5"]), 4_200)]
    );
}

#[test]
fn car03_sem_anuidade_nao_pergunta() {
    let b = card_bill(vec![
        compras(),
        seguro(),
        item("i5", "Estorno anuidade", -3_200, C::Tarifa),
    ]);
    let out = car03(&b, &ans(&[("CAR-03:anuidade", Answer::Yes)]));
    assert!(out.findings.is_empty());
    assert!(out.questions.is_empty());
}

// ---------- CAR-04: multa acima de 2% ----------

fn com_multa(fine: i64, base: i64) -> ExtractedBill {
    let mut b = card_bill(vec![
        compras(),
        item("i5", "Multa por atraso", fine, C::EncargoAtraso),
        item("i6", "Juros de mora", 283, C::EncargoAtraso),
    ]);
    b.late_fees = fees(base, fine, 283, 10);
    b
}

#[test]
fn car04_multa_de_4_por_cento_excede_o_teto_de_2() {
    let out = car04(&com_multa(3_400, 85_000), &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i5"]), 1_700)]
    );
}

#[test]
fn car04_multa_de_2_por_cento_ou_com_folga_de_arredondamento_passa() {
    assert!(
        car04(&com_multa(1_700, 85_000), &Answers::new())
            .findings
            .is_empty()
    );
    assert!(
        car04(&com_multa(1_701, 85_000), &Answers::new())
            .findings
            .is_empty()
    );
    assert_eq!(
        car04(&com_multa(1_702, 85_000), &Answers::new())
            .findings
            .len(),
        1
    );
}

#[test]
fn car04_sem_encargos_ou_base_zero_nao_acusa() {
    let b = card_bill(vec![compras()]);
    assert!(car04(&b, &Answers::new()).findings.is_empty());
    assert!(
        car04(&com_multa(3_400, 0), &Answers::new())
            .findings
            .is_empty()
    );
}

// ---------- CAR-05: soma ----------

#[test]
fn car05_soma_diferente_do_total_e_suspeita() {
    let mut b = card_bill(vec![compras(), seguro()]);
    assert!(car05(&b, &Answers::new()).findings.is_empty());
    b.total_cents += 1_000;
    assert_eq!(
        sev_refs(&car05(&b, &Answers::new())),
        vec![(Severity::Suspicious, vec![], 1_000)]
    );
}
