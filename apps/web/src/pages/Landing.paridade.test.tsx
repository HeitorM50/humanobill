import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router'
import { describe, expect, it } from 'vitest'
import indexHtml from '../../index.html?raw'
import Landing from './Landing'

/** O conteúdo do <noscript> do index.html como documento (o jsdom pode deixá-lo como texto). */
function noscriptDoc(): ParentNode {
  const doc = new DOMParser().parseFromString(indexHtml, 'text/html')
  const ns = doc.querySelector('noscript')
  if (!ns) throw new Error('index.html sem <noscript>')
  if (ns.children.length > 0) return ns
  return new DOMParser().parseFromString(ns.textContent ?? '', 'text/html').body
}

const texts = (els: Iterable<Element>) => Array.from(els, (e) => e.textContent?.replace(/\s+/g, ' ').trim())

const EXEMPLOS = ['/exemplo/telecom-1', '/exemplo/energia-1', '/exemplo/extrato-1', '/exemplo/cartao-1']

function renderLanding() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <Landing />
      </MemoryRouter>
    </QueryClientProvider>,
  )
}

describe('Landing: paridade com o <noscript> do index.html (#79)', () => {
  it('h1, títulos das seções, landmarks e exemplos diretos são os mesmos', () => {
    const ns = noscriptDoc()
    const { container } = renderLanding()

    expect(texts(ns.querySelectorAll('main h1'))).toEqual(texts(container.querySelectorAll('h1')))
    expect(texts(ns.querySelectorAll('main h2'))).toEqual(texts(container.querySelectorAll('h2')))
    // Nenhum título fora do <main> do noscript.
    expect(ns.querySelectorAll('h2')).toHaveLength(ns.querySelectorAll('main h2').length)

    for (const tag of ['header', 'nav', 'main', 'footer']) expect(ns.querySelector(tag), tag).not.toBeNull()

    for (const href of EXEMPLOS) {
      expect(ns.querySelector(`a[href="${href}"]`), `noscript ${href}`).not.toBeNull()
      expect(container.querySelector(`a[href="${href}"]`), `Landing ${href}`).not.toBeNull()
    }
  })

  it('a página renderizada traz os fatos citáveis e o link da privacidade', () => {
    const { container } = renderLanding()
    const body = container.textContent ?? ''
    for (const fato of ['24 regras', 'Grátis e sem cadastro', 'art. 42', '286 mil reclamações']) expect(body).toContain(fato)
    expect(screen.getAllByRole('link').some((a) => a.getAttribute('href') === '/privacidade')).toBe(true)
  })
})
