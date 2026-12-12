# Segurança e privacidade

Este documento descreve o modelo de acesso do HumanoBill, as proteções da API e onde cada uma
está no código. Cada item aponta para o arquivo ou teste que o comprova.

## Modelo de acesso: o link é a chave

O HumanoBill não tem conta nem login, de propósito: quem tem pressa ou dificuldade com tecnologia
não precisa se cadastrar para entender a própria conta. Por isso as rotas de uma análise
(`GET`/`PATCH /analyses/{id}` e `POST /analyses/{id}/dispute`) não exigem autenticação. A
proteção é o próprio identificador:

| Proteção | Onde |
|---|---|
| O id é um **UUID v4** (122 bits aleatórios), inviável de adivinhar ou enumerar. Id inválido responde 404, sem diferenciar de "não existe". | `crates/api/src/routes.rs` (`Uuid::new_v4`, `Uuid::parse_str`) |
| A análise **expira em 30 dias**: a API recusa leitura e escrita depois disso e um job diário apaga a linha. | `crates/api/src/routes.rs` (`RETENTION_DAYS`, checagem de `expires_at`), `migrations/0001_analyses.sql`, `infra/supabase/cron_limpeza.sql` |
| A análise **não contém dado pessoal**: o schema enviado à IA não tem campo de nome, CPF, CNPJ, endereço, telefone, e-mail, nº de instalação, agência, conta ou número do cartão. | `crates/extract/src/schema.rs` (teste `schema_sem_campos_pessoais`) |

**O que alguém com o link consegue fazer:** ler aquela análise (itens da fatura sem dado pessoal)
e responder às perguntas dela. Não consegue listar outras análises, acessar o banco nem descobrir
quem enviou a fatura.

## Proteções da API

| Risco | Proteção | Onde |
|---|---|---|
| Abuso / custo de IA | **Rate limit por IP**: upload com 10 de rajada e 1 a cada 6 min; demais escritas com 60 de rajada e 1/s | `crates/api/src/limits.rs` |
| Arquivo grande | Upload limitado a **10 MB**, com checagem do tipo real do arquivo | `crates/api/src/upload.rs` |
| Chamadas de outros sites | **CORS** restrito às origens de `CORS_ORIGIN` | `crates/api/src/main.rs` |
| Rota interna do lembrete | `POST /internal/reminders/dispatch` exige `CRON_SECRET`, comparado em **tempo constante**; sem a variável, a rota fica desligada (503) | `crates/api/src/routes/reminders.rs` (`constant_time_eq`) |
| Webhook falso do WhatsApp | Cada chamada é validada pelo **HMAC-SHA256** (`X-Hub-Signature-256`) com o segredo do app; sem as variáveis, o webhook responde 404 | `crates/api/src/routes/whatsapp.rs` |
| Prompt injection na fatura | O texto da fatura é tratado como dado; a IA só devolve JSON validado por schema e **quem decide é o motor de regras**, sem IA | `crates/extract/tests/live_injecao.rs` (teste com a IA real, rodado à mão com `--ignored` porque gasta quota), `crates/rules` |
| Reidentificação no painel | `/stats` só mostra agregados com **k-anonimato k = 5** (grupo com menos de 5 análises não aparece) | `crates/api/src/routes/stats.rs`, `STATS_MIN_GROUP` em `crates/core/src/lib.rs` |

## Banco de dados

- **RLS ligado em todas as tabelas** (`analyses`, `reminders` e `_sqlx_migrations`), sem policy
  pública: a chave anônima do Supabase não lê nada. Só a API acessa, com a conexão de servidor.
  Ver `migrations/0001_analyses.sql`, `0002_reminders.sql` e `0004_rls_sqlx_migrations.sql`.
- Consultas parametrizadas com `sqlx` (sem SQL montado por concatenação). Ver `crates/api/src/repo.rs`.

## Arquivo e logs

- O PDF ou a foto da fatura **vive só em memória** durante a requisição e nunca é gravado em disco
  nem no banco.
- Os logs têm apenas ids, tipos e latências. Há testes que capturam os logs do processo e
  procuram conteúdo da fatura e telefone: `logs_nao_contem_conteudo_da_fatura`
  (`crates/api/src/routes.rs`) e `logs_do_webhook_nao_tem_telefone_texto_nem_conteudo_da_fatura`
  (`crates/api/src/routes/whatsapp/tests.rs`).

## Segredos

- Nenhum segredo no repositório nem no histórico. O `.env` está no `.gitignore` e o
  [`.env.example`](./.env.example) só tem valores locais e instruções.
- Em produção, as chaves ficam nas variáveis de ambiente do Render (API) e da Vercel (front).
- O CI roda `cargo audit` (CVEs nas dependências Rust) em todo push na `main` e em todo pull request. Ver `.github/workflows/ci.yml`.

## Como reportar uma vulnerabilidade

Abra uma [issue](https://github.com/HeitorM50/humanobill/issues) sem detalhes sensíveis pedindo
contato, ou use o *Private vulnerability reporting* do GitHub na aba **Security** do repositório.
