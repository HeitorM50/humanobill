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

fn cesta() -> BillItem {
    item("i1", "Cesta Aurora Mais", 3_990, C::Tarifa)
}

fn saque() -> BillItem {
    item("i3", "Tarifa saque terminal", 650, C::Tarifa)
}

fn seguro() -> BillItem {
    item("i2", "Seguro Aurora Proteção", 1_490, C::ServicoAdicional)
}

// ---------- BAN-01: pacote de serviços ----------

#[test]
fn ban01_cesta_sem_resposta_e_suspeita_com_pergunta() {
    let b = bank_bill(vec![cesta(), saque()]);
    let out = ban01(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i1"]), 3_990)]
    );
    assert_eq!(out.questions.len(), 1);
    let q = &out.questions[0];
    assert_eq!(q.id, "BAN-01:i1");
    assert_eq!(q.rule_id, "BAN-01");
    assert_eq!(q.item_id.as_deref(), Some("i1"));
    assert_eq!(q.text, "Você assinou contrato para Cesta Aurora Mais?");
    assert_eq!(q.kind, QuestionKind::YesNo);
    let d = &out.findings[0];
    assert_eq!(d.original_text.as_deref(), Some("CESTA AURORA MAIS 3990"));
    assert_eq!(d.page, Some(1));
}

#[test]
fn ban01_nao_contratei_pretende_indevido_e_contratei_e_ok() {
    let b = bank_bill(vec![cesta()]);
    let out = ban01(&b, &ans(&[("BAN-01:i1", Answer::No)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i1"]), 3_990)]
    );
    let out = ban01(&b, &ans(&[("BAN-01:i1", Answer::Yes)]));
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i1"]), 3_990)]);
    // Resposta de tipo errado conta como sem resposta.
    let out = ban01(&b, &ans(&[("BAN-01:i1", Answer::Amount(1))]));
    assert_eq!(out.findings[0].severity, Severity::Suspicious);
}

#[test]
fn ban01_reconhece_pacote_por_palavra_em_qualquer_categoria_de_tarifa() {
    for (desc, cat) in [
        ("PACOTE PADRONIZADO I", C::Tarifa),
        ("Pacotes de serviços", C::Outros),
        ("TAR CESTA SERVICOS", C::Tarifa),
        ("Cesta Exclusiva", C::Plano),
    ] {
        let b = bank_bill(vec![item("i1", desc, 2_500, cat)]);
        let out = ban01(&b, &Answers::new());
        assert_eq!(
            sev_refs(&out),
            vec![(Severity::Suspicious, refs(&["i1"]), 2_500)],
            "{desc}"
        );
    }
}

#[test]
fn ban01_ignora_o_que_nao_e_pacote_e_valor_zero_ou_negativo() {
    let b = bank_bill(vec![
        saque(),
        seguro(),
        item("i4", "Estorno cesta de serviços", -3_990, C::Tarifa),
        item("i5", "Nenhuma tarifa no período", 0, C::Tarifa),
        item("i6", "IOF cesta", 100, C::Imposto),
    ]);
    let out = ban01(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.questions.is_empty());
}

// ---------- BAN-02: tarifa de serviço essencial ----------

#[test]
fn ban02_tarifa_de_saque_sem_resposta_e_suspeita_com_pergunta_por_servico() {
    let b = bank_bill(vec![cesta(), saque()]);
    let out = ban02(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i3"]), 650)]
    );
    assert_eq!(out.questions.len(), 1);
    let q = &out.questions[0];
    assert_eq!(q.id, "BAN-02:saque");
    assert_eq!(q.rule_id, "BAN-02");
    assert_eq!(q.item_id, None);
    assert_eq!(
        q.text,
        "Neste mês, você fez mais de 4 saques nos caixas eletrônicos do banco?"
    );
    assert_eq!(q.kind, QuestionKind::YesNo);
}

#[test]
fn ban02_ate_4_saques_pretende_indevido_e_mais_de_4_e_ok() {
    let b = bank_bill(vec![saque()]);
    let out = ban02(&b, &ans(&[("BAN-02:saque", Answer::No)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i3"]), 650)]
    );
    let out = ban02(&b, &ans(&[("BAN-02:saque", Answer::Yes)]));
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i3"]), 650)]);
}

#[test]
fn ban02_cada_servico_tem_sua_cota_e_sua_pergunta() {
    let b = bank_bill(vec![
        item("i1", "Tarifa extrato mensal", 300, C::Tarifa),
        item("i2", "TAR FORNEC FOLHAS CHEQUE", 1_000, C::Tarifa),
        item("i3", "SAQUEterminal", 650, C::Tarifa),
        item("i4", "Tarifa saque terminal", 650, C::Tarifa),
    ]);
    let out = ban02(&b, &ans(&[("BAN-02:extrato", Answer::No)]));
    let perguntas: Vec<(&str, &str)> = out
        .questions
        .iter()
        .map(|q| (q.id.as_str(), q.text.as_str()))
        .collect();
    assert_eq!(
        perguntas,
        vec![
            (
                "BAN-02:extrato",
                "Neste mês, você pediu mais de 2 extratos?"
            ),
            (
                "BAN-02:cheque",
                "Neste mês, você pediu mais de 10 folhas de cheque?"
            ),
            (
                "BAN-02:saque",
                "Neste mês, você fez mais de 4 saques nos caixas eletrônicos do banco?"
            ),
        ]
    );
    // Um achado por item; a resposta vale para todos os itens do mesmo serviço.
    assert_eq!(
        sev_refs(&out),
        vec![
            (Severity::Unlawful, refs(&["i1"]), 300),
            (Severity::Suspicious, refs(&["i2"]), 1_000),
            (Severity::Suspicious, refs(&["i3"]), 650),
            (Severity::Suspicious, refs(&["i4"]), 650),
        ]
    );
}

/// Res. CMN 3.919, art. 2º, § 1º, I: no caixa presencial, por opção do cliente,
/// o banco pode cobrar desde o primeiro saque ou extrato.
#[test]
fn ban02_canal_presencial_nao_entra_na_cota_gratis() {
    let b = bank_bill(vec![
        item("i1", "SAQUEpessoal", 900, C::Tarifa),
        item("i2", "Tarifa saque no guichê", 900, C::Tarifa),
        item("i3", "EXTRATOmês(P)", 400, C::Tarifa),
        item("i4", "Extrato presencial", 400, C::Tarifa),
    ]);
    let out = ban02(&b, &ans(&[("BAN-02:saque", Answer::No)]));
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.questions.is_empty());
    // O extrato pelo terminal ("(E)") continua na cota.
    let b = bank_bill(vec![item("i1", "EXTRATOmês(E)", 400, C::Tarifa)]);
    assert_eq!(ban02(&b, &Answers::new()).findings.len(), 1);
}

/// A norma não diz se o saque em rede de outra empresa (24 horas) entra na
/// cota: mesmo com "não passei de 4", fica suspeito.
#[test]
fn ban02_saque_em_rede_compartilhada_fica_no_maximo_suspeito() {
    for desc in [
        "Tarifa saque 24h",
        "TARIFA SAQUE REDE BANCO24HORAS",
        "Saque Banco 24 Horas",
    ] {
        let b = bank_bill(vec![item("i1", desc, 650, C::Tarifa)]);
        let out = ban02(&b, &ans(&[("BAN-02:saque", Answer::No)]));
        assert_eq!(
            sev_refs(&out),
            vec![(Severity::Suspicious, refs(&["i1"]), 650)],
            "{desc}"
        );
        let out = ban02(&b, &ans(&[("BAN-02:saque", Answer::Yes)]));
        assert_eq!(out.findings[0].severity, Severity::Ok, "{desc}");
    }
}

#[test]
fn ban02_ignora_pacote_produto_encargo_e_o_que_nao_e_essencial() {
    let b = bank_bill(vec![
        item("i1", "Cesta com saques ilimitados", 3_990, C::Tarifa),
        item("i2", "Seguro saque protegido", 500, C::ServicoAdicional),
        item("i3", "Tarifa TED outra instituição", 1_200, C::Tarifa),
        item("i4", "Juros saque cheque especial", 800, C::EncargoAtraso),
        item("i5", "IOF", 50, C::Imposto),
        item("i6", "Nenhuma tarifa no período", 0, C::Tarifa),
        item("i7", "Estorno tarifa saque", -650, C::Tarifa),
    ]);
    let out = ban02(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.questions.is_empty());
}

// ---------- BAN-03: produto debitado na conta ----------

#[test]
fn ban03_seguro_sem_resposta_e_suspeito_com_pergunta() {
    let b = bank_bill(vec![cesta(), seguro(), saque()]);
    let out = ban03(&b, &Answers::new());
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Suspicious, refs(&["i2"]), 1_490)]
    );
    let q = &out.questions[0];
    assert_eq!(q.id, "BAN-03:i2");
    assert_eq!(q.item_id.as_deref(), Some("i2"));
    assert_eq!(q.text, "Você contratou Seguro Aurora Proteção?");
}

#[test]
fn ban03_nao_contratei_pretende_indevido_e_contratei_e_ok() {
    let b = bank_bill(vec![seguro()]);
    let out = ban03(&b, &ans(&[("BAN-03:i2", Answer::No)]));
    assert_eq!(
        sev_refs(&out),
        vec![(Severity::Unlawful, refs(&["i2"]), 1_490)]
    );
    let out = ban03(&b, &ans(&[("BAN-03:i2", Answer::Yes)]));
    assert_eq!(sev_refs(&out), vec![(Severity::Ok, refs(&["i2"]), 1_490)]);
}

#[test]
fn ban03_reconhece_produto_por_palavra_mesmo_como_tarifa_ou_outros() {
    for desc in [
        "Título de capitalização Aurora",
        "CAPITALIZACAO MENSAL",
        "Clube de vantagens",
        "Assistência residencial",
        "Proteção cartão de débito",
        "SEGUROS DIVERSOS",
    ] {
        let b = bank_bill(vec![item("i1", desc, 990, C::Outros)]);
        assert_eq!(
            sev_refs(&ban03(&b, &Answers::new())),
            vec![(Severity::Suspicious, refs(&["i1"]), 990)],
            "{desc}"
        );
        let b = bank_bill(vec![item("i1", desc, 990, C::Tarifa)]);
        assert_eq!(ban03(&b, &Answers::new()).findings.len(), 1, "{desc}");
    }
}

#[test]
fn ban03_ignora_tarifa_comum_pacote_encargo_e_valor_nao_positivo() {
    let b = bank_bill(vec![
        cesta(),
        saque(),
        item("i4", "Juros cheque especial", 800, C::EncargoAtraso),
        item("i5", "IOF seguro", 30, C::Imposto),
        item("i6", "Estorno seguro", -1_490, C::ServicoAdicional),
        item("i7", "Nenhuma tarifa no período", 0, C::Tarifa),
    ]);
    let out = ban03(&b, &Answers::new());
    assert!(out.findings.is_empty(), "{:?}", out.findings);
    assert!(out.questions.is_empty());
}

// ---------- as três juntas: um item, uma regra ----------

#[test]
fn cada_item_cai_em_uma_regra_so() {
    let b = bank_bill(vec![
        item("i1", "Cesta com seguro e saques", 3_990, C::Tarifa),
        item("i2", "Seguro saque protegido", 500, C::ServicoAdicional),
        item("i3", "Tarifa saque", 650, C::Tarifa),
    ]);
    let n = Answers::new();
    let ids =
        |o: Output| -> Vec<String> { o.findings.into_iter().flat_map(|d| d.item_refs).collect() };
    assert_eq!(ids(ban01(&b, &n)), ["i1"]);
    assert_eq!(ids(ban03(&b, &n)), ["i2"]);
    assert_eq!(ids(ban02(&b, &n)), ["i3"]);
}
