import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import Exemplo from './Exemplo'

function json(body: unknown, status = 200) {
  return Promise.resolve(new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } }))
}

function Destino() {
  const loc = useLocation()
  return <p>{loc.pathname + loc.search}</p>
}

function setup(path: string, reply: () => Promise<Response>) {
  const fetchMock = vi.fn((_url: string, _init?: RequestInit) => reply())
  vi.stubGlobal('fetch', fetchMock)
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="exemplo/:sample" element={<Exemplo />} />
          <Route path="r/:id" element={<Destino />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  )
  return fetchMock
}

beforeEach(() => vi.unstubAllGlobals())
afterEach(() => vi.unstubAllGlobals())

describe('Exemplo: fatura de exemplo por URL direta (#72)', () => {
  it('cria a análise de demo uma única vez e vai para o resultado', async () => {
    const f = setup('/exemplo/telecom-1', () => json({ id: 'abc123' }))
    expect(await screen.findByText('/r/abc123?exemplo=telecom-1')).toBeInTheDocument()
    expect(f).toHaveBeenCalledTimes(1)
    expect(String(f.mock.calls[0][0])).toMatch(/\/analyses\/demo\/telecom-1$/)
    expect(f.mock.calls[0][1]?.method).toBe('POST')
  })

  it('exemplo desconhecido mostra a mensagem e o link para o início, sem chamar a API', () => {
    const f = setup('/exemplo/nao-existe', () => json({ id: 'x' }))
    expect(screen.getByText('Exemplo não encontrado')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Voltar ao início' })).toHaveAttribute('href', '/')
    expect(f).not.toHaveBeenCalled()
  })

  it('erro da API mostra a mensagem e o link para o início', async () => {
    setup('/exemplo/telecom-1', () => json({ error: { code: 'x', message: 'Servidor fora do ar' } }, 500))
    expect(await screen.findByText('Servidor fora do ar')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Voltar ao início' })).toBeInTheDocument()
  })
})
