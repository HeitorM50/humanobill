import { useEffect } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useNavigate, useParams } from 'react-router'
import { Alert, ButtonLink, Page, Spinner } from '../components/ui'
import { createDemoAnalysis, DEMO_SAMPLES } from '../lib/api'

/**
 * #72: /exemplo/:sample abre direto o resultado de uma fatura de exemplo,
 * para avaliador e crawler chegarem ao resultado sem clicar em nada.
 */
export default function Exemplo() {
  const { sample = '' } = useParams()
  const navigate = useNavigate()
  const valido = DEMO_SAMPLES.some((s) => s.id === sample)
  // Uma única chamada: cada POST cria uma análise nova (e conta no rate limit da demo).
  const query = useQuery({
    queryKey: ['exemplo', sample],
    queryFn: () => createDemoAnalysis(sample),
    enabled: valido,
    staleTime: Infinity,
    gcTime: Infinity,
    retry: false,
  })

  useEffect(() => {
    if (query.data) navigate(`/r/${query.data.id}?exemplo=${sample}`, { replace: true })
  }, [query.data, sample, navigate])

  if (!valido) {
    return (
      <Page width="form" className="space-y-6">
        <h1 className="text-h2">Exemplo não encontrado</h1>
        <p>Não achei esse exemplo. Escolha um na página inicial.</p>
        <ButtonLink to="/" variant="secondary">Voltar ao início</ButtonLink>
      </Page>
    )
  }

  return (
    <Page width="form" className="space-y-6">
      <h1 className="text-h2">Fatura de exemplo</h1>
      {query.isError ? (
        <>
          <Alert tone="danger" title={query.error.message} />
          <ButtonLink to="/" variant="secondary">Voltar ao início</ButtonLink>
        </>
      ) : (
        <>
          <p role="status" className="inline-flex items-center gap-2">
            <Spinner />
            Preparando a fatura de exemplo…
          </p>
          <p className="text-muted">Na primeira visita o servidor pode levar alguns segundos para acordar.</p>
        </>
      )}
    </Page>
  )
}
