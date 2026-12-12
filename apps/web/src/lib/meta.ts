export const SITE_ORIGIN = 'https://humanobill.vercel.app'

export type RouteMeta = { title: string; description: string; noindex?: boolean }

const HOME_DESCRIPTION =
  'Envie a fatura de celular, internet, TV, luz, banco ou cartão. O HumanoBill explica cada linha, aponta cobranças indevidas com a lei e entrega a contestação pronta.'

const EXACT: Record<string, RouteMeta> = {
  '/': {
    title: 'HumanoBill: confira sua fatura e conteste cobranças indevidas',
    description: HOME_DESCRIPTION,
  },
  '/analisar': {
    title: 'Enviar fatura | HumanoBill',
    description:
      'Envie o PDF ou a foto da fatura de celular, internet, TV, luz, banco ou cartão e veja em segundos o que parece cobrado indevidamente.',
  },
  '/guiado': {
    title: 'Modo passo a passo | HumanoBill',
    description:
      'Uma pergunta por tela, com botões grandes: confira sua fatura com calma e saia com o texto da contestação pronto.',
  },
  '/glossario': {
    title: 'Glossário da fatura: TUSD, ICMS, SVA e bandeira | HumanoBill',
    description:
      'O que significa cada termo da conta de luz, do celular, da internet, do banco ou do cartão, em uma frase simples.',
  },
  '/comparar': {
    title: 'Comparar duas faturas | HumanoBill',
    description: 'Veja o que mudou entre dois meses da mesma conta: itens novos, itens removidos e valores que subiram.',
  },
  '/painel': {
    title: 'Painel coletivo de cobranças indevidas | HumanoBill',
    description:
      'Os problemas que mais aparecem nas faturas enviadas ao HumanoBill, com anonimato: grupos com menos de 5 faturas não aparecem.',
  },
  '/simulador-whatsapp': {
    title: 'Simulador do bot no WhatsApp | HumanoBill',
    description: 'Veja como funciona a análise da fatura por mensagem no WhatsApp, com as faturas de exemplo.',
  },
  '/privacidade': {
    title: 'Privacidade | HumanoBill',
    description: 'O que o HumanoBill processa, quem processa, por quanto tempo e o que nunca é guardado.',
  },
  '/minhas-contas': {
    title: 'Minhas contas | HumanoBill',
    description: 'Histórico das faturas analisadas neste aparelho, sem login.',
    noindex: true,
  },
}

const RESULT: RouteMeta = {
  title: 'Resultado da análise | HumanoBill',
  description: 'Análise da fatura com as cobranças que parecem indevidas, a base legal e a contestação pronta.',
  noindex: true,
}

const REMINDER: RouteMeta = {
  title: 'Cancelar lembrete | HumanoBill',
  description: 'Cancele o lembrete por e-mail e apague o seu endereço.',
  noindex: true,
}

const NOT_FOUND: RouteMeta = {
  title: 'Página não encontrada | HumanoBill',
  description: HOME_DESCRIPTION,
  noindex: true,
}

/** Prefixo seguido de algo: `/r/` sozinho não conta. */
const hasPrefix = (pathname: string, prefix: string) => pathname.startsWith(prefix) && pathname.length > prefix.length

/** Título, descrição e indexação de cada rota. Função pura. */
export function routeMeta(pathname: string): RouteMeta {
  const exact = EXACT[pathname]
  if (exact) return exact
  if (['/r/', '/exemplo/', '/guiado/'].some((p) => hasPrefix(pathname, p))) return RESULT
  if (hasPrefix(pathname, '/lembrete/')) return REMINDER
  return NOT_FOUND
}

function setContent(selector: string, value: string) {
  document.head.querySelector(selector)?.setAttribute('content', value)
}

/** Aplica no document o título, a descrição, o canonical e o robots da rota. */
export function applyRouteMeta(pathname: string): void {
  const meta = routeMeta(pathname)
  const url = SITE_ORIGIN + pathname

  document.title = meta.title
  for (const selector of ['meta[name="description"]', 'meta[property="og:description"]', 'meta[name="twitter:description"]']) {
    setContent(selector, meta.description)
  }
  for (const selector of ['meta[property="og:title"]', 'meta[name="twitter:title"]']) {
    setContent(selector, meta.title)
  }
  setContent('meta[property="og:url"]', url)

  let canonical = document.head.querySelector<HTMLLinkElement>('link[rel="canonical"]')
  if (!canonical) {
    canonical = document.createElement('link')
    canonical.rel = 'canonical'
    document.head.appendChild(canonical)
  }
  canonical.href = url

  let robots = document.head.querySelector<HTMLMetaElement>('meta[name="robots"]')
  if (meta.noindex) {
    if (!robots) {
      robots = document.createElement('meta')
      robots.name = 'robots'
      document.head.appendChild(robots)
    }
    robots.content = 'noindex'
  } else {
    robots?.remove()
  }
}
