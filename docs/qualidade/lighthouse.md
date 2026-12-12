# Lighthouse

Medição da página inicial em produção.

- **Data e hora:** 12/12/2026, 11:15 (horário de Brasília; `fetchTime` 2026-12-12T14:15:12Z)
- **URL:** https://humanobill.vercel.app/
- **Modo:** celular, com as configurações padrão do Lighthouse 12 (emulação de tela de celular e throttling simulado). Versão 12.8.2, Chromium headless.

| Categoria | Nota (0 a 100) |
|---|---|
| Desempenho | 98 |
| Acessibilidade | 100 |
| Boas práticas | 100 |
| SEO | 100 |

Métricas de desempenho: First Contentful Paint 1,9 s; Largest Contentful Paint 1,9 s; Total Blocking Time 10 ms; Cumulative Layout Shift 0,053; Speed Index 2,4 s.

## Comando

```bash
CHROME_PATH=<caminho do Chromium> npx -y lighthouse@12 https://humanobill.vercel.app/ \
  --form-factor=mobile --screenEmulation.mobile \
  --only-categories=accessibility,best-practices,seo,performance \
  --chrome-flags="--headless=new --no-sandbox" \
  --output=json --output-path=/tmp/lh-home.json --quiet
```

O relatório JSON não fica no repositório; para conferir, rode o comando de novo. As notas variam um pouco entre execuções, principalmente a de desempenho.
