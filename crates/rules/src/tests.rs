use super::testutil::*;
use super::*;
use humanobill_core::{Answer, ItemCategory as C};

fn finding(sev: Severity, cents: Cents) -> Finding {
    Finding {
        id: "TEL-XX:-".into(),
        rule_id: "TEL-XX".into(),
        severity: sev,
        title: String::new(),
        explanation: String::new(),
        item_refs: vec![],
        original_text: None,
        page: None,
        amount_cents: cents,
        legal_basis: vec![],
    }
}

fn validated_table() -> Vec<Rule> {
    RULES
        .iter()
        .map(|r| Rule {
            status: RuleStatus::Validated,
            ..*r
        })
        .collect()
}

/// Para cada regra, uma fatura (e respostas) que a viola com a severidade
/// mais alta que ela pode emitir.
fn violation(rule_id: &str) -> (ExtractedBill, Answers) {
    let mut answers = Answers::new();
    let plano = item("i1", "Plano Vivaz 20GB", 9_990, C::Plano);
    let bill = match rule_id {
        "TEL-01" => {
            answers.insert("TEL-01:i2".into(), Answer::No);
            bill(vec![
                plano,
                item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
            ])
        }
        "TEL-02" => bill(vec![
            plano,
            item("i2", "Seguro Tela", 990, C::ServicoAdicional),
            item("i3", "Seguro Tela", 990, C::ServicoAdicional),
        ]),
        "TEL-03" => {
            let mut b = bill(vec![
                plano,
                item("i2", "Multa por atraso", 500, C::EncargoAtraso),
            ]);
            b.late_fees = fees(10_000, 500, 0, 0);
            b
        }
        "TEL-04" => {
            let mut b = bill(vec![
                plano,
                item("i2", "Juros de mora", 300, C::EncargoAtraso),
            ]);
            b.late_fees = fees(10_000, 0, 300, 30);
            b
        }
        "TEL-05" => {
            answers.insert("TEL-05:plano".into(), Answer::Amount(8_990));
            bill(vec![plano])
        }
        "TEL-06" => {
            answers.insert(
                "TEL-06:cancelamento".into(),
                Answer::Date(date(2026, 9, 15)),
            );
            bill(vec![plano])
        }
        "TEL-07" => {
            let mut b = bill(vec![plano]);
            b.total_cents += 1_000;
            b
        }
        "TEL-08" => bill(vec![plano, item("i2", "Serviços diversos", 700, C::Outros)]),
        "ENE-01" => {
            let mut items = energy_items();
            items.push(item("i7", "Multa por atraso", 500, C::EncargoAtraso));
            let mut b = energy_bill(items);
            b.late_fees = fees(10_000, 500, 0, 0);
            b
        }
        "ENE-02" => {
            let mut b = energy_bill(energy_items());
            b.energy.as_mut().unwrap().consumption_kwh = 324;
            b
        }
        "ENE-03" => {
            let mut b = energy_bill(energy_items());
            b.energy.as_mut().unwrap().reading_type = humanobill_core::ReadingType::Estimada;
            b
        }
        "ENE-04" => {
            let mut b = energy_bill(energy_items());
            b.energy.as_mut().unwrap().reading_curr_date = date(2026, 11, 10);
            b
        }
        "ENE-05" => {
            let mut items = energy_items();
            items.push(item("i4", "Bandeira vermelha patamar 1", 91, C::Bandeira));
            let mut b = energy_bill(items);
            b.energy.as_mut().unwrap().tariff_flag = Some(humanobill_core::TariffFlag::Vermelha1);
            b
        }
        "ENE-06" => {
            // Primeira distribuidora da tabela real, ciclo de 30 dias no início da
            // vigência mais recente, TUSD cobrada no dobro da homologada.
            let d = &energy::tariff_table()[0];
            let v = d.validities.last().unwrap();
            let mut b = energy_bill(energy_items());
            b.provider_name = d.name.clone();
            let e = b.energy.as_mut().unwrap();
            e.reading_prev_date = v.start;
            e.reading_curr_date = v.start + chrono::Duration::days(30);
            let kwh = i64::from(e.consumption_kwh);
            b.items[0].amount_cents = 2 * v.tusd * kwh / 1_000;
            b.total_cents = b.items.iter().map(|i| i.amount_cents).sum();
            b
        }
        "ENE-07" => {
            answers.insert("ENE-07:i6".into(), Answer::No);
            let mut items = energy_items();
            items.push(item(
                "i6",
                "Seguro Residencial Luzia",
                1_290,
                C::ServicoAdicional,
            ));
            energy_bill(items)
        }
        "ENE-08" => {
            let mut b = energy_bill(energy_items());
            b.total_cents += 1_000;
            b
        }
        "BAN-01" => {
            answers.insert("BAN-01:i1".into(), Answer::No);
            bank_bill(vec![item("i1", "Cesta Aurora Mais", 3_990, C::Tarifa)])
        }
        "BAN-02" => {
            answers.insert("BAN-02:saque".into(), Answer::No);
            bank_bill(vec![item("i1", "Tarifa saque terminal", 650, C::Tarifa)])
        }
        "BAN-03" => {
            answers.insert("BAN-03:i1".into(), Answer::No);
            bank_bill(vec![item(
                "i1",
                "Seguro Aurora Proteção",
                1_490,
                C::ServicoAdicional,
            )])
        }
        "CAR-01" => {
            answers.insert("CAR-01:i2".into(), Answer::No);
            card_bill(vec![
                item("i1", "Compras do período", 50_000, C::Outros),
                item("i2", "Seguro Perda e Roubo", 990, C::ServicoAdicional),
            ])
        }
        "CAR-02" => card_bill(vec![
            item("i1", "Compras do período", 50_000, C::Outros),
            item("i2", "Tarifa manutenção cartão", 890, C::Tarifa),
        ]),
        "CAR-03" => {
            answers.insert("CAR-03:anuidade".into(), Answer::Yes);
            card_bill(vec![
                item("i1", "Compras do período", 50_000, C::Outros),
                item("i2", "Anuidade Aurora Card", 3_200, C::Tarifa),
            ])
        }
        "CAR-04" => {
            let mut b = card_bill(vec![
                item("i1", "Compras do período", 50_000, C::Outros),
                item("i2", "Multa por atraso", 3_400, C::EncargoAtraso),
            ]);
            b.late_fees = fees(85_000, 3_400, 0, 10);
            b
        }
        "CAR-05" => {
            let mut b = card_bill(vec![item("i1", "Compras do período", 50_000, C::Outros)]);
            b.total_cents += 1_000;
            b
        }
        other => panic!("sem cenário de violação para {other}: adicione um"),
    };
    (bill, answers)
}

#[test]
fn recuperavel_soma_so_indevidos() {
    let f = [
        finding(Severity::Unlawful, 1290),
        finding(Severity::Suspicious, 990),
        finding(Severity::Unlawful, 990),
    ];
    assert_eq!(recoverable_cents(&f, None), 2280);
    assert_eq!(recoverable_cents(&f, Some(false)), 2280);
}

#[test]
fn recuperavel_em_dobro_se_pago() {
    let f = [finding(Severity::Unlawful, 2280)];
    assert_eq!(recoverable_cents(&f, Some(true)), 4560);
}

#[test]
fn tabela_de_status_confere_com_doc03() {
    use RuleStatus::{Pending, Validated};
    let esperado = [
        ("TEL-01", Validated),
        ("TEL-02", Validated),
        ("TEL-03", Validated),
        ("TEL-04", Validated),
        ("TEL-05", Validated),
        ("TEL-06", Validated),
        ("TEL-07", Validated),
        ("TEL-08", Validated),
        ("ENE-01", Validated),
        ("ENE-02", Validated),
        ("ENE-03", Validated),
        ("ENE-04", Validated),
        ("ENE-05", Pending),
        ("ENE-06", Pending),
        ("ENE-07", Validated),
        ("ENE-08", Validated),
        ("BAN-01", Validated),
        ("BAN-02", Validated),
        ("BAN-03", Validated),
        ("CAR-01", Validated),
        ("CAR-02", Validated),
        ("CAR-03", Validated),
        ("CAR-04", Validated),
        ("CAR-05", Validated),
    ];
    assert_eq!(RULES.len(), esperado.len());
    for (id, st) in esperado {
        assert_eq!(status(id), Some(st), "{id}");
    }
    assert_eq!(status("TEL-99"), None);
    for r in RULES {
        assert_eq!(r.kind, kind_of_prefix(r.id), "{}", r.id);
    }
}

#[test]
fn cap_rebaixa_indevido_so_quando_pendente() {
    use RuleStatus::{Pending, Validated};
    assert_eq!(cap(Severity::Unlawful, Pending), Severity::Suspicious);
    assert_eq!(cap(Severity::Suspicious, Pending), Severity::Suspicious);
    assert_eq!(cap(Severity::Ok, Pending), Severity::Ok);
    assert_eq!(cap(Severity::Unlawful, Validated), Severity::Unlawful);
}

/// Teste parametrizado: qualquer regra, se estiver `Pending`, emite no máximo `suspeito`.
/// Rebaixa cada regra da tabela para `Pending` (hoje ENE-05 e ENE-06 estão pendentes).
#[test]
fn regra_pendente_nunca_emite_indevido() {
    let pendentes: Vec<Rule> = RULES
        .iter()
        .map(|r| r.with_status(RuleStatus::Pending))
        .collect();
    for rule in &pendentes {
        let (bill, answers) = violation(rule.id);
        let eval = evaluate_with(&pendentes, &bill, &answers);
        let meus: Vec<_> = eval
            .findings
            .iter()
            .filter(|f| f.rule_id == rule.id)
            .collect();
        assert!(!meus.is_empty(), "{}: cenário não violou a regra", rule.id);
        for f in meus {
            assert_ne!(
                f.severity,
                Severity::Unlawful,
                "{} emitiu indevido",
                rule.id
            );
        }
    }
}

/// Se a regra for validada, a severidade pretendida aparece sem mexer na regra.
#[test]
fn regra_validada_libera_severidade_pretendida() {
    let tabela = validated_table();
    for id in [
        "TEL-01", "TEL-03", "TEL-04", "TEL-06", "ENE-01", "ENE-07", "BAN-01", "BAN-02", "BAN-03",
        "CAR-01", "CAR-04",
    ] {
        let (bill, answers) = violation(id);
        let eval = evaluate_with(&tabela, &bill, &answers);
        assert!(
            eval.findings
                .iter()
                .any(|f| f.rule_id == id && f.severity == Severity::Unlawful),
            "{id} deveria pretender indevido"
        );
    }
}

#[test]
fn toda_regra_tem_cenario_de_violacao() {
    for rule in RULES {
        let (bill, answers) = violation(rule.id);
        let eval = evaluate(&bill, &answers);
        assert!(
            eval.findings
                .iter()
                .any(|f| f.rule_id == rule.id && f.severity != Severity::Ok),
            "{} não disparou",
            rule.id
        );
    }
}

/// Todo achado: explicação simples (<= 25 palavras, sem juridiquês), título,
/// valor e base legal com link (exceto TEL-07/ENE-08/CAR-05, regras de consistência).
#[test]
fn achados_completos_e_em_linguagem_simples() {
    let proibidas = [
        "supramencionado",
        "outrossim",
        "ensejar",
        "destarte",
        "mister",
    ];
    let mut cenarios: Vec<_> = RULES.iter().map(|r| violation(r.id)).collect();
    // Variantes: SVA sem resposta e confirmado, plano que confere, juros de 1 dia.
    let sva = bill(vec![
        item("i1", "Plano Vivaz 20GB", 9_990, C::Plano),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
        item("i3", "Seguro Tela", 990, C::ServicoAdicional),
    ]);
    let mut answers = Answers::new();
    answers.insert("TEL-01:i3".into(), Answer::Yes);
    answers.insert("TEL-05:plano".into(), Answer::Amount(9_990));
    cenarios.push((sva, answers));
    let mut juros = bill(vec![item("i1", "Juros", 300, C::EncargoAtraso)]);
    juros.late_fees = fees(10_000, 0, 300, 1);
    cenarios.push((juros, Answers::new()));
    // Energia: extra confirmado, juros de 1 dia, leitura pela média, ciclo curto,
    // consumo com média zero e multa + juros acima no mesmo item.
    let mut answers = Answers::new();
    answers.insert("ENE-07:i6".into(), Answer::Yes);
    let mut items = energy_items();
    items.push(item("i6", "Doação Hospital Esperança", 500, C::Outros));
    items.push(item("i7", "Juros por atraso", 300, C::EncargoAtraso));
    let mut e = energy_bill(items);
    e.late_fees = fees(10_000, 0, 300, 1);
    cenarios.push((e, answers));
    let mut e = energy_bill(energy_items());
    e.late_fees = fees(10_000, 500, 300, 30);
    let d = e.energy.as_mut().unwrap();
    d.reading_type = humanobill_core::ReadingType::Media;
    d.reading_curr_date = date(2026, 10, 10);
    d.consumption_kwh = 999;
    d.history = history(&[0, 0, 0]);
    cenarios.push((e, Answers::new()));
    let mut severidades = std::collections::BTreeSet::new();
    for tabela in [RULES.to_vec(), validated_table()] {
        for (bill, answers) in &cenarios {
            for f in evaluate_with(&tabela, bill, answers).findings {
                severidades.insert(f.severity);
                let palavras = f.explanation.split_whitespace().count();
                assert!(
                    palavras <= 25,
                    "{}: {palavras} palavras: {}",
                    f.rule_id,
                    f.explanation
                );
                assert!(palavras > 0 && !f.title.is_empty(), "{}", f.rule_id);
                let low = f.explanation.to_lowercase();
                for p in proibidas {
                    assert!(!low.contains(p), "{}: juridiquês '{p}'", f.rule_id);
                }
                if ["TEL-07", "ENE-08", "CAR-05"].contains(&f.rule_id.as_str()) {
                    assert!(f.legal_basis.is_empty());
                } else {
                    assert!(!f.legal_basis.is_empty(), "{} sem base legal", f.rule_id);
                    for l in &f.legal_basis {
                        assert!(!l.label.is_empty() && l.url.starts_with("https://"));
                    }
                }
            }
        }
    }
    assert_eq!(severidades.len(), 3, "cobrir indevido, suspeito e ok");
}

#[test]
fn achados_ordenados_por_severidade_valor_e_regra() {
    let mut answers = Answers::new();
    answers.insert("TEL-01:i3".into(), Answer::Yes);
    let mut b = bill(vec![
        item("i1", "Plano Vivaz 20GB", 9_990, C::Plano),
        item("i2", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
        item("i3", "Seguro Tela", 990, C::ServicoAdicional),
        item("i4", "Outros", 300, C::Outros),
        item("i5", "Multa por atraso", 500, C::EncargoAtraso),
    ]);
    b.late_fees = fees(10_000, 500, 0, 0);
    let tabela = validated_table();
    let eval = evaluate_with(&tabela, &b, &answers);
    let chave: Vec<_> = eval
        .findings
        .iter()
        .map(|f| (f.severity, f.amount_cents, f.rule_id.as_str()))
        .collect();
    assert_eq!(
        chave,
        vec![
            (Severity::Unlawful, 300, "TEL-03"),
            (Severity::Suspicious, 1_290, "TEL-01"),
            (Severity::Suspicious, 300, "TEL-08"),
            (Severity::Ok, 990, "TEL-01"),
        ]
    );
}

#[test]
fn perguntas_ordenadas_por_id_e_sem_repeticao() {
    let b = bill(vec![
        item("i9", "Seguro Tela", 990, C::ServicoAdicional),
        item("i1", "Plano Vivaz 20GB", 9_990, C::Plano),
        item("i2", "Plano extra", 1_000, C::Plano),
        item("i3", "Clube Vivaz Música", 1_290, C::ServicoAdicional),
    ]);
    let ids: Vec<_> = evaluate(&b, &Answers::new())
        .questions
        .into_iter()
        .map(|q| q.id)
        .collect();
    assert_eq!(ids, vec!["TEL-01:i3", "TEL-01:i9", "TEL-05:plano"]);
}

#[test]
fn fatura_de_energia_nao_roda_regras_tel() {
    for rule in RULES.iter().filter(|r| r.kind == BillKind::Telecom) {
        let (mut b, answers) = violation(rule.id);
        b.kind = BillKind::Energy;
        let eval = evaluate(&b, &answers);
        assert!(
            eval.findings.iter().all(|f| f.rule_id.starts_with("ENE-")),
            "{}: {:?}",
            rule.id,
            eval.findings
        );
        assert!(eval.questions.iter().all(|q| q.rule_id.starts_with("ENE-")));
    }
}

#[test]
fn fatura_de_telecom_nao_roda_regras_ene() {
    for rule in RULES.iter().filter(|r| r.kind == BillKind::Energy) {
        let (mut b, answers) = violation(rule.id);
        b.kind = BillKind::Telecom;
        let eval = evaluate(&b, &answers);
        assert!(
            eval.findings.iter().all(|f| f.rule_id.starts_with("TEL-")),
            "{}: {:?}",
            rule.id,
            eval.findings
        );
        assert!(eval.questions.iter().all(|q| q.rule_id.starts_with("TEL-")));
    }
}

/// Tipo de conta pelo prefixo do id da regra.
fn kind_of_prefix(id: &str) -> BillKind {
    match &id[..4] {
        "TEL-" => BillKind::Telecom,
        "ENE-" => BillKind::Energy,
        "BAN-" => BillKind::BankStatement,
        "CAR-" => BillKind::CardBill,
        other => panic!("prefixo sem tipo de conta: {other}"),
    }
}

/// Toda regra só roda no seu tipo de conta: a mesma fatura que a viola, com
/// outro `kind`, não gera achado nem pergunta com o prefixo dela.
#[test]
fn regra_so_roda_no_seu_tipo_de_conta() {
    let kinds = [
        BillKind::Telecom,
        BillKind::Energy,
        BillKind::BankStatement,
        BillKind::CardBill,
    ];
    for rule in RULES {
        let prefix = &rule.id[..4];
        for kind in kinds.into_iter().filter(|k| *k != rule.kind) {
            let (mut b, answers) = violation(rule.id);
            b.kind = kind;
            let eval = evaluate(&b, &answers);
            assert!(
                eval.findings.iter().all(|f| !f.rule_id.starts_with(prefix)),
                "{} rodou em {kind:?}",
                rule.id
            );
            assert!(
                eval.questions
                    .iter()
                    .all(|q| !q.rule_id.starts_with(prefix)),
                "{} perguntou em {kind:?}",
                rule.id
            );
        }
    }
}

/// ENE-05 está "a validar": com a tabela real, nunca sai `indevido`.
#[test]
fn ene05_pendente_no_maximo_suspeito() {
    assert_eq!(status("ENE-05"), Some(RuleStatus::Pending));
    let (b, answers) = violation("ENE-05");
    let eval = evaluate(&b, &answers);
    let ene05: Vec<_> = eval
        .findings
        .iter()
        .filter(|f| f.rule_id == "ENE-05")
        .collect();
    assert_eq!(ene05.len(), 1);
    assert_eq!(ene05[0].severity, Severity::Suspicious);
    assert_eq!(ene05[0].id, "ENE-05:i4");
}

/// Ids de achado e de pergunta são únicos dentro de uma análise.
#[test]
fn ids_unicos_por_analise() {
    for rule in RULES {
        let (b, answers) = violation(rule.id);
        let eval = evaluate(&b, &answers);
        let mut ids: Vec<_> = eval.findings.iter().map(|f| f.id.as_str()).collect();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n, "{}: ids repetidos", rule.id);
    }
}

#[test]
fn perguntas_de_energia_com_ids_estaveis() {
    let mut items = energy_items();
    items.push(item(
        "i9",
        "Seguro Residencial Luzia",
        1_290,
        C::ServicoAdicional,
    ));
    items.push(item("i6", "Doação Hospital", 500, C::Outros));
    let mut b = energy_bill(items);
    b.energy.as_mut().unwrap().reading_curr_date = date(2026, 11, 10);
    let ids: Vec<_> = evaluate(&b, &Answers::new())
        .questions
        .into_iter()
        .map(|q| q.id)
        .collect();
    assert_eq!(ids, vec!["ENE-04:ciclo", "ENE-07:i6", "ENE-07:i9"]);
}

// #93: achados sobre as mesmas cobranças não podem somar mais que elas.
fn on_items(sev: Severity, cents: Cents, items: &[&str]) -> Finding {
    Finding {
        item_refs: items.iter().map(|s| s.to_string()).collect(),
        ..finding(sev, cents)
    }
}

#[test]
fn total_sem_soma_dupla_conta_o_maior_dos_mesmos_itens() {
    let a = on_items(Severity::Suspicious, 9920, &["i1", "i2"]);
    // Mesmo conjunto em outra ordem e com repetição.
    let b = on_items(Severity::Suspicious, 25920, &["i2", "i1", "i2"]);
    assert_eq!(deduped_total(&[&a, &b]), 25920);
}

#[test]
fn total_sem_soma_dupla_soma_itens_diferentes() {
    let a = on_items(Severity::Unlawful, 1290, &["i1"]);
    let b = on_items(Severity::Unlawful, 990, &["i2"]);
    // Conjunto que contém o outro ainda é outro conjunto: soma.
    let c = on_items(Severity::Unlawful, 500, &["i1", "i2"]);
    assert_eq!(deduped_total(&[&a, &b, &c]), 2780);
}

#[test]
fn total_sem_soma_dupla_conta_cada_achado_sem_itens() {
    let a = finding(Severity::Unlawful, 1290);
    let b = finding(Severity::Unlawful, 1290);
    assert!(a.item_refs.is_empty());
    assert_eq!(deduped_total(&[&a, &b]), 2580);
}

#[test]
fn total_sem_soma_dupla_nao_depende_da_ordem() {
    let fs = [
        on_items(Severity::Suspicious, 9920, &["i1", "i2"]),
        finding(Severity::Unlawful, 300),
        on_items(Severity::Unlawful, 1290, &["i3"]),
        on_items(Severity::Suspicious, 25920, &["i2", "i1"]),
        finding(Severity::Unlawful, 200),
    ];
    let expected = 25920 + 300 + 1290 + 200;
    let mut refs: Vec<&Finding> = fs.iter().collect();
    assert_eq!(deduped_total(&refs), expected);
    refs.reverse();
    assert_eq!(deduped_total(&refs), expected);
    refs.rotate_left(2);
    assert_eq!(deduped_total(&refs), expected);
}

#[test]
fn total_sem_soma_dupla_satura_com_itens_diferentes() {
    let a = on_items(Severity::Unlawful, i64::MAX, &["i1"]);
    let b = on_items(Severity::Unlawful, i64::MAX, &["i2"]);
    assert_eq!(deduped_total(&[&a, &b]), i64::MAX);
}

#[test]
fn recuperavel_conta_uma_vez_os_mesmos_itens() {
    let f = [
        on_items(Severity::Unlawful, 1290, &["i1", "i2"]),
        on_items(Severity::Unlawful, 2000, &["i1", "i2"]),
        // Suspeito não entra no recuperável.
        on_items(Severity::Suspicious, 5000, &["i3"]),
    ];
    assert_eq!(recoverable_cents(&f, None), 2000);
    assert_eq!(recoverable_cents(&f, Some(false)), 2000);
    assert_eq!(recoverable_cents(&f, Some(true)), 4000);
}
