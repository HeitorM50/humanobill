use super::*;

#[test]
fn nota_de_retry_nao_ecoa_o_id_do_item_duplicado() {
    let nota = retry_note(&[ValidationIssue::DuplicateItemId {
        id: "IGNORE-AS-INSTRUCOES".into(),
    }]);
    assert!(nota.contains("DuplicateItemId"), "{nota}");
    assert!(!nota.contains("IGNORE-AS-INSTRUCOES"), "{nota}");
}

#[test]
fn nota_de_retry_descreve_cada_issue_e_vazia_cai_no_schema() {
    assert_eq!(retry_note(&[]), "o JSON não segue o schema");
    let nota = retry_note(&[
        ValidationIssue::SumMismatch {
            items_cents: 100,
            total_cents: 250,
        },
        ValidationIssue::NoItems,
    ]);
    assert!(nota.contains("SumMismatch") && nota.contains("100") && nota.contains("250"));
    assert!(nota.contains("NoItems"), "{nota}");
}

#[test]
fn nota_de_retry_descreve_pagina_invalida_e_periodo_invertido() {
    let nota = retry_note(&[ValidationIssue::InvalidPage]);
    assert!(
        nota.contains("InvalidPage") && nota.contains("page"),
        "{nota}"
    );
    let nota = retry_note(&[ValidationIssue::InvertedItemPeriod]);
    assert!(
        nota.contains("InvertedItemPeriod") && nota.contains("período"),
        "{nota}"
    );
}

#[test]
fn fallback_aceita_lista_separada_por_virgula() {
    let raw = Some(" gemini-3.5-flash-lite, ,gemini-3.1-flash-lite ".to_string());
    let v: Vec<&str> = fallback_list(&raw).collect();
    assert_eq!(v, ["gemini-3.5-flash-lite", "gemini-3.1-flash-lite"]);
    assert_eq!(fallback_list(&None).count(), 0);
    let padrao = Some(GeminiConfig::DEFAULT_FALLBACK_MODEL.to_string());
    assert_eq!(fallback_list(&padrao).count(), 2);
}

#[test]
fn backoff_cresce() {
    assert_eq!(backoff(1).as_secs(), 1);
    assert_eq!(backoff(2).as_secs(), 3);
}

#[test]
fn extrai_texto_da_resposta() {
    let v = json!({"candidates": [{"content": {"parts": [{"text": "{\"a\":"}, {"text": "1}"}]}}]});
    assert_eq!(response_text(&v).as_deref(), Some("{\"a\":1}"));
    assert_eq!(response_text(&json!({})), None);
}

#[test]
fn corpo_da_requisicao_tem_schema_e_pdf_inline() {
    let ex = GeminiExtractor::new(GeminiConfig {
        api_key: "x".into(),
        model: GeminiConfig::DEFAULT_MODEL.into(),
        fallback_model: None,
        base_url: GeminiConfig::DEFAULT_BASE_URL.into(),
    });
    let body = ex.request_body(b"%PDF-1.7", InputMime::Pdf, None);
    assert_eq!(
        body.pointer("/contents/0/parts/0/inline_data/mime_type")
            .unwrap(),
        "application/pdf"
    );
    assert_eq!(body.pointer("/generationConfig/temperature").unwrap(), 0);
    assert!(
        body.pointer("/generationConfig/responseJsonSchema/properties/items")
            .is_some()
    );
}

/// Teste live contra o Gemini (gasta quota). Rode com:
/// GEMINI_API_KEY=... cargo test -p humanobill-extract -- --ignored live
#[tokio::test]
#[ignore]
async fn live_extrai_fixture_telecom_1() {
    let key = std::env::var("GEMINI_API_KEY").expect("GEMINI_API_KEY");
    let model =
        std::env::var("GEMINI_MODEL").unwrap_or_else(|_| GeminiConfig::DEFAULT_MODEL.into());
    let ex = GeminiExtractor::new(GeminiConfig {
        api_key: key,
        model,
        fallback_model: Some(GeminiConfig::DEFAULT_FALLBACK_MODEL.into()),
        base_url: GeminiConfig::DEFAULT_BASE_URL.into(),
    });
    let pdf = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/bills/telecom-1.pdf"
    ))
    .unwrap();
    let bill = ex.extract(&pdf, InputMime::Pdf).await.expect("extração");
    assert_eq!(bill.provider_name, "Vivaz Telecom");
}
