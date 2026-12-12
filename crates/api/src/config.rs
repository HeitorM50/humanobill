//! Configuração lida do ambiente. Falha cedo se faltar algo obrigatório.

use std::path::PathBuf;

use axum::http::HeaderValue;
use humanobill_extract::GeminiConfig;

use crate::mailer::ResendConfig;

/// Segredo que nunca aparece em `Debug`/log.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(<oculto>)")
    }
}

/// Bot do WhatsApp (Cloud API da Meta, #58). Só liga com as quatro variáveis obrigatórias.
#[derive(Debug, Clone)]
pub struct WhatsappConfig {
    /// Texto combinado com a Meta na verificação do webhook (`hub.verify_token`).
    pub verify_token: Secret,
    /// Segredo do app: assina o corpo do webhook (`X-Hub-Signature-256`).
    pub app_secret: Secret,
    /// Token de acesso da Graph API (baixar mídia e enviar mensagem).
    pub token: Secret,
    /// Id do número de telefone da conta (não é o número em si).
    pub phone_id: String,
    /// Base da Graph API, sem barra final. Sobrescrevível para testes.
    pub graph_url: String,
}

impl WhatsappConfig {
    pub const DEFAULT_GRAPH_URL: &'static str = "https://graph.facebook.com/v23.0";
}

#[derive(Debug, Clone)]
pub struct Config {
    pub port: u16,
    pub database_url: String,
    pub cors_origins: Vec<HeaderValue>,
    /// `None` = upload real desligado (a demo continua funcionando).
    pub gemini: Option<GeminiConfig>,
    pub fixtures_dir: PathBuf,
    /// `None` = lembrete por e-mail desligado (RF18); o resto da API segue normal.
    pub resend: Option<ResendConfig>,
    /// Protege `POST /internal/reminders/dispatch`. `None` = rota desligada.
    pub cron_secret: Option<Secret>,
    /// Endereço público do front, usado nos links dos e-mails (sem barra final).
    pub web_url: String,
    /// `None` = webhook do WhatsApp desligado (as rotas respondem 404). O simulador segue ligado.
    pub whatsapp: Option<WhatsappConfig>,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ConfigError {
    #[error("variável obrigatória ausente: {0}")]
    Missing(&'static str),
    #[error("valor inválido em {0}")]
    Invalid(&'static str),
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|k| std::env::var(k).ok().filter(|v| !v.trim().is_empty()))
    }

    /// Versão testável: recebe a função de leitura das variáveis.
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let port = match get("PORT") {
            Some(p) => p.parse().map_err(|_| ConfigError::Invalid("PORT"))?,
            None => 8080,
        };
        let database_url = get("DATABASE_URL").ok_or(ConfigError::Missing("DATABASE_URL"))?;
        let cors_origins = get("CORS_ORIGIN")
            .ok_or(ConfigError::Missing("CORS_ORIGIN"))?
            .split(',')
            .map(|o| {
                // O navegador manda a origem sem barra final: aceita "https://x.app/" no env.
                HeaderValue::from_str(o.trim().trim_end_matches('/'))
                    .map_err(|_| ConfigError::Invalid("CORS_ORIGIN"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let gemini = get("GEMINI_API_KEY").map(|api_key| GeminiConfig {
            api_key,
            model: get("GEMINI_MODEL").unwrap_or_else(|| GeminiConfig::DEFAULT_MODEL.into()),
            fallback_model: Some(
                get("GEMINI_FALLBACK_MODEL")
                    .unwrap_or_else(|| GeminiConfig::DEFAULT_FALLBACK_MODEL.into()),
            ),
            base_url: get("GEMINI_BASE_URL")
                .unwrap_or_else(|| GeminiConfig::DEFAULT_BASE_URL.into()),
        });
        let fixtures_dir = get("FIXTURES_DIR")
            .unwrap_or_else(|| "fixtures".into())
            .into();
        // Lembrete só liga com chave E remetente: não presume domínio (P11).
        // Vazio ou só espaços = não configurado (igual ao `from_env`), mesmo vindo direto do lookup.
        let not_blank = |k: &str| get(k).filter(|v| !v.trim().is_empty());
        let resend = match (not_blank("RESEND_API_KEY"), not_blank("RESEND_FROM")) {
            (Some(api_key), Some(from)) => Some(ResendConfig {
                api_key,
                from,
                base_url: get("RESEND_BASE_URL")
                    .unwrap_or_else(|| ResendConfig::DEFAULT_BASE_URL.into()),
            }),
            _ => None,
        };
        let cron_secret = not_blank("CRON_SECRET").map(Secret);
        // Sem WEB_URL, usa a primeira origem do CORS (o front).
        let web_url = match get("WEB_URL") {
            Some(u) => u,
            None => cors_origins
                .first()
                .and_then(|o| o.to_str().ok())
                .unwrap_or_default()
                .to_string(),
        }
        .trim()
        .trim_end_matches('/')
        .to_string();
        // O webhook só liga com as quatro variáveis: sem uma delas ele não funciona.
        let whatsapp = match (
            not_blank("WHATSAPP_VERIFY_TOKEN"),
            not_blank("WHATSAPP_APP_SECRET"),
            not_blank("WHATSAPP_TOKEN"),
            not_blank("WHATSAPP_PHONE_ID"),
        ) {
            (Some(verify_token), Some(app_secret), Some(token), Some(phone_id)) => {
                Some(WhatsappConfig {
                    verify_token: Secret(verify_token),
                    app_secret: Secret(app_secret),
                    token: Secret(token),
                    phone_id: phone_id.trim().to_string(),
                    graph_url: not_blank("WHATSAPP_GRAPH_URL")
                        .unwrap_or_else(|| WhatsappConfig::DEFAULT_GRAPH_URL.into())
                        .trim()
                        .trim_end_matches('/')
                        .to_string(),
                })
            }
            _ => None,
        };
        Ok(Self {
            port,
            database_url,
            cors_origins,
            gemini,
            fixtures_dir,
            resend,
            cron_secret,
            web_url,
            whatsapp,
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod edge_tests {
    use std::collections::HashMap;

    use super::*;

    fn base() -> HashMap<&'static str, &'static str> {
        HashMap::from([
            ("DATABASE_URL", "postgres://x"),
            ("CORS_ORIGIN", "https://a.app"),
        ])
    }

    fn cfg(m: &HashMap<&str, &str>) -> Result<Config, ConfigError> {
        Config::from_lookup(|k| m.get(k).map(|v| v.to_string()))
    }

    #[test]
    fn porta_nos_limites_do_u16() {
        for (txt, esperado) in [("0", 0), ("1", 1), ("65535", 65535), ("08080", 8080)] {
            let mut m = base();
            m.insert("PORT", txt);
            assert_eq!(cfg(&m).unwrap().port, esperado, "PORT={txt}");
        }
    }

    #[test]
    fn porta_invalida_em_varios_formatos() {
        for txt in [
            "65536",
            "-1",
            "1.5",
            "8080 ",
            " 8080",
            "8_080",
            "٨٠٨٠",
            "0x1F90",
            "1e3",
            "porta",
            "",
            "99999999999999999999",
        ] {
            let mut m = base();
            m.insert("PORT", txt);
            assert_eq!(
                cfg(&m).unwrap_err(),
                ConfigError::Invalid("PORT"),
                "PORT={txt:?}"
            );
        }
    }

    #[test]
    fn ordem_de_validacao_porta_depois_banco_depois_cors() {
        let m = HashMap::from([("PORT", "abc")]);
        assert_eq!(cfg(&m).unwrap_err(), ConfigError::Invalid("PORT"));
        let m = HashMap::new();
        assert_eq!(cfg(&m).unwrap_err(), ConfigError::Missing("DATABASE_URL"));
    }

    #[test]
    fn mensagens_de_erro_em_portugues_citam_a_variavel() {
        assert_eq!(
            ConfigError::Missing("DATABASE_URL").to_string(),
            "variável obrigatória ausente: DATABASE_URL"
        );
        assert_eq!(
            ConfigError::Invalid("PORT").to_string(),
            "valor inválido em PORT"
        );
    }

    #[test]
    fn cors_com_barras_repetidas_e_varias_origens() {
        let mut m = base();
        m.insert(
            "CORS_ORIGIN",
            "https://a.app///,  http://localhost:5173/ ,https://b.app",
        );
        let c = cfg(&m).unwrap();
        let origens: Vec<&str> = c.cors_origins.iter().map(|o| o.to_str().unwrap()).collect();
        assert_eq!(
            origens,
            ["https://a.app", "http://localhost:5173", "https://b.app"]
        );
    }

    #[test]
    fn cors_com_quebra_de_linha_ou_controle_e_invalido_contra_injecao_de_cabecalho() {
        for origem in [
            "https://a.app\r\nX-Evil: 1",
            "https://a.app\nX-Evil: 1",
            "https://a.app\u{7f}",
            "https://a.app\u{0}",
        ] {
            let mut m = base();
            m.insert("CORS_ORIGIN", origem);
            assert_eq!(
                cfg(&m).unwrap_err(),
                ConfigError::Invalid("CORS_ORIGIN"),
                "{origem:?}"
            );
        }
    }

    #[test]
    fn gemini_so_liga_com_chave_e_usa_padroes_para_o_resto() {
        let mut m = base();
        m.insert("GEMINI_MODEL", "modelo-x"); // sem chave: ignorado
        m.insert("GEMINI_FALLBACK_MODEL", "fb");
        assert!(cfg(&m).unwrap().gemini.is_none());

        m.remove("GEMINI_MODEL");
        m.remove("GEMINI_FALLBACK_MODEL");
        m.insert("GEMINI_API_KEY", "k");
        let g = cfg(&m).unwrap().gemini.unwrap();
        assert_eq!(g.api_key, "k");
        assert_eq!(g.model, GeminiConfig::DEFAULT_MODEL);
        assert_eq!(
            g.fallback_model.as_deref(),
            Some(GeminiConfig::DEFAULT_FALLBACK_MODEL)
        );
        assert_eq!(g.base_url, GeminiConfig::DEFAULT_BASE_URL);
    }

    #[test]
    fn gemini_com_tudo_customizado_e_chave_com_espacos_e_unicode_preservada() {
        let mut m = base();
        m.insert("GEMINI_API_KEY", " chave ção 🔑 ");
        m.insert("GEMINI_MODEL", "m1");
        m.insert("GEMINI_FALLBACK_MODEL", "m2,m3");
        m.insert("GEMINI_BASE_URL", "http://127.0.0.1:9999");
        let g = cfg(&m).unwrap().gemini.unwrap();
        assert_eq!(g.api_key, " chave ção 🔑 ");
        assert_eq!(g.model, "m1");
        assert_eq!(g.fallback_model.as_deref(), Some("m2,m3"));
        assert_eq!(g.base_url, "http://127.0.0.1:9999");
    }

    #[test]
    fn pasta_de_fixtures_padrao_e_customizada() {
        assert_eq!(
            cfg(&base()).unwrap().fixtures_dir,
            PathBuf::from("fixtures")
        );
        let mut m = base();
        m.insert("FIXTURES_DIR", "/tmp/pasta com espaço/ação");
        assert_eq!(
            cfg(&m).unwrap().fixtures_dir,
            PathBuf::from("/tmp/pasta com espaço/ação")
        );
    }

    #[test]
    fn database_url_e_repassada_sem_alteracao() {
        let mut m = base();
        m.insert(
            "DATABASE_URL",
            "postgres://u:p%40ss@h:5432/db?sslmode=require",
        );
        assert_eq!(
            cfg(&m).unwrap().database_url,
            "postgres://u:p%40ss@h:5432/db?sslmode=require"
        );
    }
}
