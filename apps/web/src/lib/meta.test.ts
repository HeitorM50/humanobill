import { beforeEach, describe, expect, it } from 'vitest'
import { applyRouteMeta, routeMeta } from './meta'

describe('routeMeta', () => {
  it.each([
    ['/', 'HumanoBill: confira sua fatura e conteste cobranças indevidas', false],
    ['/glossario', 'Glossário da fatura: TUSD, ICMS, SVA e bandeira | HumanoBill', false],
    ['/guiado', 'Modo passo a passo | HumanoBill', false],
    ['/guiado/abc', 'Resultado da análise | HumanoBill', true],
    ['/r/abc', 'Resultado da análise | HumanoBill', true],
    ['/exemplo/telecom-1', 'Resultado da análise | HumanoBill', true],
    ['/minhas-contas', 'Minhas contas | HumanoBill', true],
    ['/nao-existe', 'Página não encontrada | HumanoBill', true],
  ])('%s', (pathname, title, noindex) => {
    const meta = routeMeta(pathname)
    expect(meta.title).toBe(title)
    expect(Boolean(meta.noindex)).toBe(noindex)
  })
})

describe('applyRouteMeta', () => {
  beforeEach(() => {
    document.head.innerHTML = `
      <title>antigo</title>
      <meta name="description" content="antiga" />
      <meta property="og:title" content="antigo" />
      <meta property="og:description" content="antiga" />
      <meta property="og:url" content="https://humanobill.vercel.app/" />
      <meta name="twitter:title" content="antigo" />
      <meta name="twitter:description" content="antiga" />
    `
  })

  const canonical = () => document.head.querySelector<HTMLLinkElement>('link[rel="canonical"]')
  const robots = () => document.head.querySelector<HTMLMetaElement>('meta[name="robots"]')
  const content = (selector: string) => document.head.querySelector(selector)?.getAttribute('content')

  it('troca título, descrição, canonical e robots conforme a rota', () => {
    applyRouteMeta('/glossario')
    const glossario = routeMeta('/glossario')
    expect(document.title).toBe(glossario.title)
    expect(content('meta[name="description"]')).toBe(glossario.description)
    expect(content('meta[property="og:title"]')).toBe(glossario.title)
    expect(content('meta[name="twitter:description"]')).toBe(glossario.description)
    expect(content('meta[property="og:url"]')).toBe('https://humanobill.vercel.app/glossario')
    expect(canonical()?.getAttribute('href')).toBe('https://humanobill.vercel.app/glossario')
    expect(robots()).toBeNull()

    applyRouteMeta('/r/abc')
    expect(robots()?.getAttribute('content')).toBe('noindex')
    expect(document.head.querySelectorAll('link[rel="canonical"]')).toHaveLength(1)

    applyRouteMeta('/')
    expect(robots()).toBeNull()
    expect(canonical()?.getAttribute('href')).toBe('https://humanobill.vercel.app/')
    expect(document.title).toBe('HumanoBill: confira sua fatura e conteste cobranças indevidas')
  })
})
