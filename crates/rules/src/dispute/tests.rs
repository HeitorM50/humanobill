use super::*;
use crate::evaluate;
use humanobill_core::{Answer, Answers};

fn fixture(name: &str) -> ExtractedBill {
    let p = format!(
        "{}/../../fixtures/extracted/{name}.json",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn indevidos(bill: &ExtractedBill, answers: &Answers) -> Vec<Finding> {
    evaluate(bill, answers)
        .findings
        .into_iter()
        .filter(|f| f.severity == Severity::Unlawful)
        .collect()
}

// RF11 "Texto com os achados selecionados": item, valor, mês, base legal, pedido e protocolo.
#[test]
fn texto_cita_itens_valor_mes_base_legal_e_protocolo() {
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    assert_eq!(fs.len(), 2);
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, Some(false), None).unwrap();
    assert!(d.text.contains("Vivaz Fibra"));
    assert!(d.text.contains("outubro de 2026"));
    assert!(d.text.contains("Multa por atraso: R$ 3,60"));
    assert!(d.text.contains("Juros por atraso: R$ 2,40"));
    assert!(d.text.contains("RGC Anatel art. 78"));
    assert!(d.text.contains("Total contestado: R$ 6,00"));
    assert!(d.text.contains("cancelamento dessas cobranças"));
    assert!(d.text.contains("número de protocolo"));
    assert_eq!(d.total_cents, 600);
    assert_eq!(d.disclaimer, DISCLAIMER);
}

#[test]
fn fatura_paga_pede_dobro_com_rgc_64() {
    let bill = fixture("telecom-1");
    let mut answers = Answers::new();
    answers.insert("TEL-01:i2".into(), Answer::No);
    let fs = indevidos(&bill, &answers);
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, Some(true), None).unwrap();
    assert!(d.text.contains("Clube Vivaz Música: R$ 12,90"));
    assert!(
        d.text
            .contains("devolução em dobro do valor cobrado indevidamente (R$ 25,80)")
    );
    assert!(d.text.contains("art. 64"));
}

#[test]
fn protocolo_informado_aparece_no_texto() {
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, None, Some(" 2026111012345 ")).unwrap();
    assert!(d.text.contains("protocolo 2026111012345"));
}

// RF11 "Nenhum achado selecionado".
#[test]
fn selecao_vazia_e_erro() {
    assert_eq!(
        build(&fixture("telecom-3"), &[], None, None),
        Err(DisputeError::Empty)
    );
}

#[test]
fn achado_ok_nao_pode_ser_contestado() {
    let bill = fixture("telecom-1");
    let mut answers = Answers::new();
    answers.insert("TEL-01:i2".into(), Answer::Yes);
    let ev = evaluate(&bill, &answers);
    let ok: Vec<&Finding> = ev
        .findings
        .iter()
        .filter(|f| f.severity == Severity::Ok)
        .collect();
    assert!(matches!(
        build(&bill, &ok, None, None),
        Err(DisputeError::NotDisputable(_))
    ));
}

// RF12: ordem dos passos e prazos.
#[test]
fn passos_de_telecom_na_ordem_com_prazos() {
    let titles: Vec<String> = steps(BillKind::Telecom)
        .into_iter()
        .map(|s| s.title)
        .collect();
    assert_eq!(titles, ["SAC da operadora", "Anatel", "consumidor.gov.br"]);
    let d = deadlines(BillKind::Telecom);
    assert!(d.contains(&"A operadora tem 30 dias para responder".to_string()));
    assert!(d.contains(&"Você pode contestar cobranças de até 3 anos".to_string()));
}

#[test]
fn passos_de_energia_na_ordem() {
    let titles: Vec<String> = steps(BillKind::Energy)
        .into_iter()
        .map(|s| s.title)
        .collect();
    assert_eq!(
        titles,
        ["Distribuidora", "Ouvidoria", "ANEEL", "consumidor.gov.br"]
    );
}

#[test]
fn links_oficiais_sao_https() {
    for kind in [
        BillKind::Telecom,
        BillKind::Energy,
        BillKind::BankStatement,
        BillKind::CardBill,
    ] {
        for s in steps(kind) {
            if let Some(u) = s.url {
                assert!(u.starts_with("https://"), "{u}");
            }
        }
    }
}

// RF11 + RF12 de ponta a ponta para energia (energia-2): avalia, seleciona os
// indevidos (multa da ENE-01 e seguro negado da ENE-07) e gera a contestação.
fn energia_2_indevidos() -> (ExtractedBill, Vec<Finding>) {
    let bill = fixture("energia-2");
    let mut answers = Answers::new();
    answers.insert("ENE-07:i6".into(), Answer::No);
    let fs = indevidos(&bill, &answers);
    (bill, fs)
}

#[test]
fn contestacao_de_energia_em_aberto_cita_a_ren() {
    let (bill, fs) = energia_2_indevidos();
    let ids: Vec<&str> = fs.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["ENE-07:i6", "ENE-01:i7"]);
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, Some(false), None).unwrap();
    assert!(
        d.text.contains("Sou cliente da Luzia Energia"),
        "{}",
        d.text
    );
    assert!(
        d.text
            .contains("fatura de outubro de 2026 (vencimento em 10/11/2026)")
    );
    assert!(d.text.contains("Seguro Residencial Luzia: R$ 12,90"));
    assert!(d.text.contains("Multa por atraso: R$ 5,17"));
    assert!(d.text.contains("REN ANEEL 1.000/2021, art. 343"));
    assert!(d.text.contains("REN ANEEL 1.000/2021, arts. 331 e 413"));
    assert!(d.text.contains("CDC art. 39, III"));
    assert!(d.text.contains("Total contestado: R$ 18,07"));
    assert!(d.text.contains("art. 413 da REN ANEEL 1.000/2021"));
    assert!(d.text.contains("art. 323 da REN ANEEL 1.000/2021"));
    assert!(d.text.contains("art. 408 da REN ANEEL 1.000/2021"));
    assert!(!d.text.contains("Anatel"));
    assert!(
        !d.text.contains("60 ciclos"),
        "docs/03: não afirmar 60 ciclos"
    );
    assert!(d.text.contains("número de protocolo"));
    assert_eq!(d.total_cents, 1_807);
    let titles: Vec<&str> = d.steps.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        ["Distribuidora", "Ouvidoria", "ANEEL", "consumidor.gov.br"]
    );
    assert_eq!(d.deadlines, deadlines(BillKind::Energy));
    assert_eq!(d.disclaimer, DISCLAIMER);
}

#[test]
fn contestacao_de_energia_paga_pede_dobro_com_cdc_42_e_ren_323() {
    let (bill, fs) = energia_2_indevidos();
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, Some(true), Some("2026111099")).unwrap();
    assert!(
        d.text
            .contains("devolução em dobro do valor cobrado indevidamente (R$ 36,14)")
    );
    assert!(d.text.contains(
        "art. 42 do Código de Defesa do Consumidor e o art. 323 da REN ANEEL 1.000/2021"
    ));
    assert!(
        !d.text.contains("art. 413"),
        "fatura paga: dobro, não suspensão"
    );
    assert!(d.text.contains("protocolo 2026111099"));
}

#[test]
fn contestacao_de_telecom_nao_cita_a_ren() {
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    let refs: Vec<&Finding> = fs.iter().collect();
    for paid in [None, Some(true)] {
        let d = build(&bill, &refs, paid, None).unwrap();
        assert!(!d.text.contains("REN ANEEL"), "{}", d.text);
    }
}

// Regressão: a soma dos achados com valores absurdos estourava i64 (panic em debug).
#[test]
fn soma_de_achados_acima_de_i64_max_nao_estoura() {
    let bill = fixture("telecom-2");
    let base = indevidos(&bill, &Answers::new())
        .into_iter()
        .next()
        .expect("telecom-2 tem achado indevido");
    let a = Finding {
        amount_cents: i64::MAX,
        ..base.clone()
    };
    let b = Finding {
        amount_cents: i64::MAX,
        ..base
    };
    let refs: Vec<&Finding> = vec![&a, &b];
    for paid in [None, Some(true)] {
        let d = build(&bill, &refs, paid, None).expect("não deve dar panic nem erro");
        // Soma saturada em i64::MAX, nunca um valor "enrolado".
        assert_eq!(d.total_cents, i64::MAX);
        assert!(
            d.text
                .contains("Total contestado: R$ 92.233.720.368.547.758,07")
        );
        assert!(d.text.contains("Itens contestados:"));
    }
}

// Regressão: valores negativos extremos também saturam (no piso), sem panic.
#[test]
fn soma_de_achados_abaixo_de_i64_min_nao_estoura() {
    let bill = fixture("telecom-2");
    let base = indevidos(&bill, &Answers::new())
        .into_iter()
        .next()
        .expect("telecom-2 tem achado indevido");
    let a = Finding {
        amount_cents: i64::MIN,
        ..base.clone()
    };
    let b = Finding {
        amount_cents: i64::MIN,
        ..base
    };
    let refs: Vec<&Finding> = vec![&a, &b];
    let d = build(&bill, &refs, Some(true), None).expect("não deve dar panic");
    assert_eq!(d.total_cents, i64::MIN);
    assert!(d.text.contains("Total contestado:"));
}

// RF17 "Roteiro com os achados": apresentar-se, citar o mês, citar cada item e o
// valor, pedir o estorno e pedir o protocolo, nessa ordem e numerados.
#[test]
fn roteiro_de_ligacao_segue_a_ordem_do_rf17() {
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    let refs: Vec<&Finding> = fs.iter().collect();
    let roteiro = call_script(&bill, &refs, Some(false));
    let titulos: Vec<&str> = roteiro.iter().map(|p| p.title.as_str()).collect();
    assert_eq!(
        titulos,
        [
            "Apresente-se",
            "Diga o mês da fatura",
            "Cite o item 1 de 2",
            "Cite o item 2 de 2",
            "Peça o estorno",
            "Peça o número do protocolo",
        ]
    );
    assert!(roteiro[0].say.contains("Vivaz Fibra"));
    assert!(roteiro[1].say.contains("outubro de 2026"));
    assert!(roteiro[1].say.contains("10/11/2026"));
    assert!(roteiro[2].say.contains("Multa por atraso"));
    assert!(roteiro[2].say.contains("R$ 3,60"));
    assert!(roteiro[2].say.contains("RGC Anatel art. 78"));
    assert!(roteiro[3].say.contains("Juros por atraso"));
    assert!(roteiro[3].say.contains("R$ 2,40"));
    assert!(roteiro[4].say.contains("R$ 6,00"));
    assert!(roteiro[4].say.contains("cancelamento"));
    assert!(roteiro[5].say.contains("número do protocolo"));
}

#[test]
fn roteiro_de_fatura_paga_pede_dobro() {
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    let refs: Vec<&Finding> = fs.iter().collect();
    let roteiro = call_script(&bill, &refs, Some(true));
    let estorno = &roteiro[roteiro.len() - 2].say;
    assert!(estorno.contains("devolução em dobro"), "{estorno}");
    assert!(estorno.contains("R$ 12,00"), "{estorno}");
    assert!(estorno.contains("art. 64"), "{estorno}");
}

#[test]
fn roteiro_de_energia_em_aberto_pede_suspensao_da_parcela() {
    let (bill, fs) = energia_2_indevidos();
    let refs: Vec<&Finding> = fs.iter().collect();
    let roteiro = call_script(&bill, &refs, Some(false));
    assert!(roteiro[0].say.contains("Luzia Energia"));
    let estorno = &roteiro[roteiro.len() - 2].say;
    assert!(estorno.contains("suspensão"), "{estorno}");
    assert!(estorno.contains("art. 413"), "{estorno}");
    assert!(!estorno.contains("Anatel"));
}

// Texto fixo, sem IA: a mesma entrada dá sempre o mesmo roteiro.
#[test]
fn roteiro_e_deterministico() {
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    let refs: Vec<&Finding> = fs.iter().collect();
    assert_eq!(
        call_script(&bill, &refs, None),
        call_script(&bill, &refs, None)
    );
}

#[test]
fn protocolo_valido_so_aceita_digitos_e_hifen_ate_30() {
    for ok in ["", "2026111012345", "2026-1110-12345", &"9".repeat(30)] {
        assert!(protocol_is_valid(ok), "{ok:?} deveria ser válido");
    }
    for ruim in [
        "<script>",
        "ABC123",
        "2026 111",
        "2026/111",
        "12.345",
        "１２３",
        &"9".repeat(31),
    ] {
        assert!(!protocol_is_valid(ruim), "{ruim:?} deveria ser inválido");
    }
}

#[test]
fn mes_por_extenso() {
    assert_eq!(month_pt("2026-10"), "outubro de 2026");
    assert_eq!(month_pt("2026-13"), "2026-13");
}

#[test]
fn ids_de_achado_sao_estaveis() {
    let ev = evaluate(&fixture("telecom-1"), &Answers::new());
    let ids: Vec<&str> = ev.findings.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&"TEL-01:i2"));
    assert!(ids.contains(&"TEL-01:i3"));
}

// ---------- extrato bancário (#54) ----------

/// extrato-1 com a cesta e o saque contestados ("não contratei" e "não passei de 4").
fn extrato_1_indevidos() -> (ExtractedBill, Vec<Finding>) {
    let bill = fixture("extrato-1");
    let mut answers = Answers::new();
    answers.insert("BAN-01:i1".into(), Answer::No);
    answers.insert("BAN-02:saque".into(), Answer::No);
    let fs = indevidos(&bill, &answers);
    (bill, fs)
}

#[test]
fn contestacao_de_extrato_cita_o_extrato_a_norma_do_cmn_e_pede_estorno_em_dobro() {
    let (bill, fs) = extrato_1_indevidos();
    let ids: Vec<&str> = fs.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["BAN-01:i1", "BAN-02:i3"]);
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, None, None).unwrap();
    assert!(
        d.text.contains(
            "Sou cliente de Banco Aurora e contesto cobranças do extrato da minha conta corrente de outubro de 2026 (período até 31/10/2026)"
        ),
        "{}",
        d.text
    );
    assert!(!d.text.contains("vencimento"), "extrato não vence");
    assert!(
        d.text
            .contains("Cesta Aurora Mais (pacote de tarifas): R$ 39,90")
    );
    assert!(d.text.contains("Tarifa de saque no terminal: R$ 6,50"));
    assert!(d.text.contains("Res. CMN 3.919/2010, arts. 8º e 9º, I"));
    assert!(d.text.contains("Res. CMN 3.919/2010, art. 2º, I"));
    assert!(d.text.contains("Total contestado: R$ 46,40"));
    assert!(d.text.contains("estorno dos valores na minha conta"));
    assert!(d.text.contains("devolução em dobro"));
    assert!(d.text.contains("art. 42 do Código de Defesa do Consumidor"));
    assert!(d.text.contains("Peço uma resposta em até 7 dias corridos"));
    for outro_setor in ["Anatel", "ANEEL", "REN ", "RGC"] {
        assert!(!d.text.contains(outro_setor), "{outro_setor}: {}", d.text);
    }
    // Nada de prazo legal de SAC atribuído a decreto (a aplicação a bancos está a validar).
    assert!(!d.text.contains("Decreto"), "{}", d.text);
    assert_eq!(d.total_cents, 4_640);
    let titles: Vec<&str> = d.steps.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "SAC do banco",
            "Ouvidoria",
            "Banco Central",
            "consumidor.gov.br"
        ]
    );
    assert_eq!(d.steps[2].url.as_deref(), Some(BCB_RECLAMACAO_URL));
    assert!(d.steps[2].description.contains("Registrato"));
    assert_eq!(d.deadlines, deadlines(BillKind::BankStatement));
}

#[test]
fn contestacao_de_extrato_paga_pede_dobro_sem_norma_setorial() {
    let (bill, fs) = extrato_1_indevidos();
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, Some(true), None).unwrap();
    assert!(
        d.text
            .contains("devolução em dobro do valor cobrado indevidamente (R$ 92,80)")
    );
    assert!(
        d.text
            .contains("conforme o art. 42 do Código de Defesa do Consumidor.\n"),
        "{}",
        d.text
    );
}

#[test]
fn roteiro_de_extrato_fala_do_extrato_e_do_estorno() {
    let (bill, fs) = extrato_1_indevidos();
    let refs: Vec<&Finding> = fs.iter().collect();
    let roteiro = call_script(&bill, &refs, None);
    assert!(roteiro[0].say.contains("Sou cliente de Banco Aurora"));
    assert!(roteiro[0].say.contains("no extrato da minha conta"));
    assert_eq!(roteiro[1].title, "Diga o mês do extrato");
    assert!(roteiro[1].say.contains("outubro de 2026"));
    assert!(roteiro[1].say.contains("31/10/2026"));
    let estorno = &roteiro[roteiro.len() - 2].say;
    assert!(estorno.contains("R$ 46,40"), "{estorno}");
    assert!(estorno.contains("estorno na minha conta"), "{estorno}");
}

#[test]
fn passos_de_banco_e_cartao_na_ordem_com_prazos() {
    let titulos = |k| -> Vec<String> { steps(k).into_iter().map(|s| s.title).collect() };
    assert_eq!(
        titulos(BillKind::BankStatement),
        [
            "SAC do banco",
            "Ouvidoria",
            "Banco Central",
            "consumidor.gov.br"
        ]
    );
    assert_eq!(
        titulos(BillKind::CardBill),
        [
            "SAC do cartão",
            "Ouvidoria",
            "Banco Central",
            "consumidor.gov.br"
        ]
    );
    let d = deadlines(BillKind::CardBill);
    assert!(d.contains(&"A ouvidoria tem até 10 dias úteis para responder".to_string()));
    assert!(d.iter().any(|x| x.contains("Banco Central")));
}

// ---------- fatura do cartão (#55) ----------

#[test]
fn contestacao_de_cartao_cita_a_fatura_o_cdc_52_e_pede_estorno_na_proxima() {
    let bill = fixture("cartao-1");
    let mut answers = Answers::new();
    answers.insert("CAR-01:i3".into(), Answer::No);
    let fs = indevidos(&bill, &answers);
    let ids: Vec<&str> = fs.iter().map(|f| f.id.as_str()).collect();
    assert_eq!(ids, ["CAR-04:i5", "CAR-01:i3"]);
    let refs: Vec<&Finding> = fs.iter().collect();
    let d = build(&bill, &refs, Some(false), None).unwrap();
    assert!(
        d.text.contains(
            "Sou cliente de Aurora Card e contesto cobranças da fatura do cartão de outubro de 2026 (vencimento em 10/11/2026)"
        ),
        "{}",
        d.text
    );
    assert!(d.text.contains("Multa por atraso: R$ 17,00"));
    assert!(d.text.contains("CDC art. 52, § 1º"));
    assert!(d.text.contains("Seguro Perda e Roubo: R$ 9,90"));
    assert!(d.text.contains("CDC art. 39, III"));
    assert!(d.text.contains("Total contestado: R$ 26,90"));
    assert!(d.text.contains("estorno dos valores na próxima fatura"));
    assert!(d.text.contains("Peço uma resposta em até 7 dias corridos"));
    for outro_setor in ["Anatel", "ANEEL", "REN ", "RGC", "Decreto"] {
        assert!(!d.text.contains(outro_setor), "{outro_setor}: {}", d.text);
    }
    let titles: Vec<&str> = d.steps.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "SAC do cartão",
            "Ouvidoria",
            "Banco Central",
            "consumidor.gov.br"
        ]
    );
    let d = build(&bill, &refs, Some(true), None).unwrap();
    assert!(
        d.text
            .contains("devolução em dobro do valor cobrado indevidamente (R$ 53,80)")
    );
    let roteiro = call_script(&bill, &refs, Some(false));
    assert!(roteiro[0].say.contains("na fatura do meu cartão"));
    assert_eq!(roteiro[1].title, "Diga o mês da fatura");
    let estorno = &roteiro[roteiro.len() - 2].say;
    assert!(estorno.contains("estorno na próxima fatura"), "{estorno}");
}

// #93: na energia-1, ENE-02 e ENE-03 apontam i1 e i2. Somados davam R$ 358,40,
// mais que a fatura inteira (R$ 331,82).
#[test]
fn energia_1_nao_soma_em_dobro_ene02_e_ene03() {
    let bill = fixture("energia-1");
    let fs = evaluate(&bill, &Answers::new()).findings;
    let pick = |rule: &str| {
        fs.iter()
            .find(|f| f.rule_id == rule)
            .unwrap_or_else(|| panic!("energia-1 sem {rule}"))
    };
    let (ene02, ene03) = (pick("ENE-02"), pick("ENE-03"));
    let mut items02 = ene02.item_refs.clone();
    let mut items03 = ene03.item_refs.clone();
    items02.sort();
    items03.sort();
    assert_eq!(items02, ["i1", "i2"]);
    assert_eq!(items03, items02);
    assert_eq!(ene02.amount_cents + ene03.amount_cents, 35840);

    for refs in [vec![ene02, ene03], vec![ene03, ene02]] {
        let d = build(&bill, &refs, None, None).unwrap();
        assert_eq!(d.total_cents, 25920);
        assert!(d.total_cents <= bill.total_cents);
        assert_eq!(bill.total_cents, 33182);
        assert!(d.text.contains(
            "Total contestado: R$ 259,20.\nAlgumas cobranças aparecem em mais de um problema e foram contadas uma vez só no total.\n\n"
        ));
        // O roteiro de ligação usa o mesmo total.
        let script = call_script(&bill, &refs, None);
        assert!(
            script
                .iter()
                .any(|s| s.say.contains("O total contestado é R$ 259,20."))
        );
        assert!(!script.iter().any(|s| s.say.contains("358,40")));
    }
}

#[test]
fn contestacao_sem_sobreposicao_nao_ganha_a_frase_nova() {
    // telecom-2: 2 indevidos em itens diferentes.
    let bill = fixture("telecom-2");
    let fs = indevidos(&bill, &Answers::new());
    let refs: Vec<&Finding> = fs.iter().collect();
    assert_ne!(refs[0].item_refs, refs[1].item_refs);
    let soma: Cents = refs.iter().map(|f| f.amount_cents).sum();
    for paid in [None, Some(false), Some(true)] {
        let d = build(&bill, &refs, paid, None).unwrap();
        assert_eq!(d.total_cents, soma);
        assert!(!d.text.contains("contadas uma vez só"));
        // Formato de antes: uma linha em branco depois do total.
        assert!(
            d.text
                .contains(&format!("Total contestado: {}.\n\n", brl(soma)))
        );
    }
}
