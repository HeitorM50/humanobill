import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'
import { Link, useNavigate } from 'react-router'
import penUrl from '../assets/caneta-marca-texto.svg'
import disputeUrl from '../assets/passo-conteste.svg'
import understandUrl from '../assets/passo-entenda.svg'
import sendUrl from '../assets/passo-envie.svg'
import { Alert, Button, ButtonLink, Card, Icon, Paper, PaperHeader, PaperLine, PaperTotal } from '../components/ui'
import { createDemoAnalysis, DEMO_GROUPS, DEMO_SAMPLES } from '../lib/api'
import { formatBRL } from '../lib/format'

/** Os mesmos exemplos do `<noscript>` do index.html (o teste de paridade confere). */
const DIRECT_SAMPLES = DEMO_SAMPLES.filter((s) => ['telecom-1', 'energia-1', 'extrato-1', 'cartao-1'].includes(s.id))

const LINK = 'font-semibold text-accent underline underline-offset-4'
const SECTION = 'mx-auto max-w-page px-5 pb-8 md:px-10 md:pb-14'

const STEPS = [
  { t: 'Envie', d: 'Mande o PDF ou uma foto da sua fatura.', img: sendUrl },
  { t: 'Entenda', d: 'Cada item explicado em português simples.', img: understandUrl },
  { t: 'Conteste', d: 'Se algo parecer errado, você leva o texto pronto.', img: disputeUrl },
]

/**
 * Fatura sintética (marca fictícia) que ilustra a ideia do produto: papel, marca-texto e anotação.
 * É decorativa: o título e o subtítulo ao lado já dizem tudo, por isso fica fora da leitura de tela.
 */
function HeroBill() {
  return (
    <div aria-hidden="true" className="relative mb-8 w-full max-w-md md:justify-self-end">
      <Paper className="-rotate-2 text-caption lg:text-body">
        <PaperHeader>
          <span>Vivaz Telecom</span>
          <span className="font-normal text-muted">10/2026</span>
        </PaperHeader>
        <ul>
          <PaperLine label="PLANO VZ CONTROLE 20GB" value="99,90" />
          <PaperLine label="CLUBE VZ MUS" value="12,90" highlight>
            Assinatura de música. Você pediu isso?
          </PaperLine>
          <PaperLine label="SEG TELA" value="9,90" highlight>
            Seguro da tela, cobrado à parte.
          </PaperLine>
        </ul>
        {/* Espaço à direita para a caneta não cobrir o valor. */}
        <PaperTotal className="pr-12">
          <span>Total</span>
          <span>{formatBRL(12270)}</span>
        </PaperTotal>
      </Paper>
      <img src={penUrl} alt="" aria-hidden="true" width={60} height={110} className="absolute -right-4 -bottom-12 h-auto w-18" />
    </div>
  )
}

export default function Landing() {
  const navigate = useNavigate()
  const [choosing, setChoosing] = useState(false)
  const demo = useMutation({
    mutationFn: createDemoAnalysis,
    onSuccess: (a, sample) => navigate(`/r/${a.id}?exemplo=${sample}`),
  })

  return (
    <>
      <section aria-labelledby="abertura-t" className="bg-accent text-on-accent">
        <div className="mx-auto grid max-w-page gap-8 px-5 py-8 md:grid-cols-[1.1fr_0.9fr] md:items-center md:gap-6 md:px-10 md:py-14">
          <div className="flex flex-col gap-5">
            <h1 id="abertura-t" className="text-display">Sua conta, em português claro.</h1>
            <p className="max-w-md text-h4 leading-normal">
              Descubra em segundos se você está pagando o que não deve, e conteste com o texto pronto.
            </p>
            <p className="max-w-md text-body">
              Grátis e sem cadastro. Funciona com fatura de celular, internet e TV, conta de luz, extrato do banco e fatura do cartão de crédito.
            </p>
            <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap">
              <Button
                variant="tertiary"
                className="foco-sobre-azul"
                onClick={() => setChoosing((v) => !v)}
                aria-expanded={choosing}
                aria-controls="exemplos"
              >
                Testar com fatura de exemplo
              </Button>
              <ButtonLink to="/analisar" variant="onDark">Enviar minha fatura</ButtonLink>
            </div>
            {/* RF22: para quem se perde em telas cheias. Uma coisa por tela, botões grandes. */}
            <div className="flex flex-col gap-1">
              <ButtonLink to="/guiado" variant="onDark" className="min-h-14! sm:w-fit">Prefiro passo a passo</ButtonLink>
              <p className="text-caption">Uma coisa de cada vez, com botões grandes.</p>
            </div>
            <p className="flex gap-2 text-caption">
              {/* Caixa da altura de uma linha: o cadeado fica alinhado com a primeira linha do texto. */}
              <span className="flex h-[1.5em] items-center">
                <Icon name="lock" size={16} />
              </span>
              <span>
                O arquivo da fatura não é guardado, e nome, CPF e endereço não são extraídos.{' '}
                <Link to="/privacidade" className="foco-sobre-azul font-semibold underline underline-offset-4">
                  Como cuidamos dos seus dados
                </Link>
              </span>
            </p>
          </div>
          <HeroBill />
        </div>
      </section>

      {choosing && (
        <section id="exemplos" aria-labelledby="exemplos-t" className="mx-auto max-w-page px-5 pt-8 md:px-10 md:pt-14">
          <Card>
            <h2 id="exemplos-t" className="text-h3">Escolha um exemplo</h2>
            <div className="mt-4 grid gap-6 md:grid-cols-2">
              {DEMO_GROUPS.map((g, gi) => (
                <div key={g} role="group" aria-labelledby={`grupo-${gi}`}>
                  <h3 id={`grupo-${gi}`} className="font-sans text-h4 tracking-normal text-muted">{g}</h3>
                  <ul className="mt-3 space-y-3">
                    {DEMO_SAMPLES.filter((s) => s.group === g).map((s) => (
                      <li key={s.id}>
                        <Button variant="secondary" className="w-full" disabled={demo.isPending} onClick={() => demo.mutate(s.id)}>
                          <span className="min-w-0 flex-1 text-left break-words">{s.title}</span>
                          <span className="text-caption font-normal text-muted">{s.kind}</span>
                        </Button>
                      </li>
                    ))}
                  </ul>
                </div>
              ))}
            </div>
            {demo.isPending && <p role="status" className="mt-4 text-muted">Abrindo o exemplo…</p>}
            {demo.isError && (
              <Alert tone="danger" role="alert" className="mt-4">
                <p>{demo.error.message}</p>
              </Alert>
            )}
          </Card>
        </section>
      )}

      <section aria-labelledby="como-funciona" className="mx-auto max-w-page px-5 py-8 md:px-10 md:py-14">
        {/* tabIndex -1: o link "Como funciona" da navegação traz o foco para cá. */}
        <h2 id="como-funciona" tabIndex={-1} className="text-h2">Como funciona</h2>
        <ol className="mt-6 grid divide-y divide-line border-y border-line md:grid-cols-3 md:divide-x md:divide-y-0">
          {STEPS.map((s, i) => (
            <li key={s.t} className="grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-1 py-5 md:px-6 md:first:pl-0 md:last:pr-0">
              <img src={s.img} alt="" aria-hidden="true" width={48} height={48} className="row-span-2 size-12" />
              <h3 className="text-h3">{i + 1}. {s.t}</h3>
              <p className="text-muted">{s.d}</p>
            </li>
          ))}
        </ol>
        {/* RF16: atalho discreto, para quem já analisou duas faturas. */}
        <p className="mt-6 max-w-text text-muted">
          Já analisou duas faturas?{' '}
          <Link to="/comparar" className="inline-flex min-h-11.5 items-center font-semibold text-accent underline underline-offset-4">
            Comparar duas faturas
          </Link>
        </p>
        {/* #62: link discreto para os números anônimos da demo pública. */}
        <p className="max-w-text text-muted">
          <Link to="/painel" className="inline-flex min-h-11.5 items-center font-semibold text-accent underline underline-offset-4">
            Painel coletivo: as cobranças indevidas mais comuns, sem identificar ninguém
          </Link>
        </p>
      </section>

      {/* Fatos citáveis. O <noscript> do index.html repete estes títulos e textos (Landing.paridade.test.tsx). */}
      <section aria-labelledby="exemplos-diretos" className={SECTION}>
        <h2 id="exemplos-diretos" className="text-h2">Ver um exemplo direto</h2>
        <p className="mt-4 max-w-text">Abra uma fatura de exemplo já analisada, sem enviar nada. As marcas são fictícias.</p>
        <ul className="mt-4 max-w-text list-disc space-y-2 pl-6">
          {DIRECT_SAMPLES.map((s) => (
            <li key={s.id}>
              <Link to={`/exemplo/${s.id}`} className={`inline-flex min-h-11.5 items-center ${LINK}`}>{s.title}</Link>
            </li>
          ))}
        </ul>
      </section>

      <section aria-labelledby="para-quem" className={SECTION}>
        <h2 id="para-quem" className="text-h2">Para quem é</h2>
        <p className="mt-4 max-w-text">
          Para quem paga as próprias contas e não sabe se está sendo cobrado certo. Quem prefere ir com calma tem o modo passo a passo, com uma pergunta por tela e botões grandes.
        </p>
        <ul className="mt-4 max-w-text list-disc space-y-2 pl-6">
          <li><strong>Telecom:</strong> celular, internet e TV por assinatura.</li>
          <li><strong>Luz:</strong> conta de energia, com consumo, leitura e bandeira tarifária.</li>
          <li><strong>Banco:</strong> extrato da conta, com tarifas e pacotes de serviços.</li>
          <li><strong>Cartão de crédito:</strong> fatura, com anuidade, seguros, tarifas e encargos.</li>
        </ul>
      </section>

      <section aria-labelledby="o-que-faz" className={SECTION}>
        <h2 id="o-que-faz" className="text-h2">O que o HumanoBill faz</h2>
        <ol className="mt-4 max-w-text list-decimal space-y-2 pl-6">
          <li>
            <strong>Entende:</strong> cada item da fatura ganha uma frase simples, como “Imposto estadual cobrado sobre a energia”. Termos difíceis, como TUSD, ICMS e SVA, estão explicados no{' '}
            <Link to="/glossario" className={LINK}>glossário de termos</Link>.
          </li>
          <li><strong>Detecta:</strong> 24 regras apontam o que está indevido ou suspeito, sempre com o trecho original da fatura e o artigo da lei.</li>
          <li><strong>Pergunta:</strong> “Você contratou este serviço?” Um toque em “Não contratei” reavalia na hora.</li>
          <li><strong>Calcula:</strong> quanto parece indevido e quanto dá para recuperar, em dobro se já foi pago.</li>
          <li>
            <strong>Contesta:</strong> entrega o texto pronto para colar no chat, WhatsApp ou e-mail da empresa, com o passo a passo de onde reclamar (SAC, agência reguladora, consumidor.gov.br ou Banco Central) e os prazos.
          </li>
        </ol>
      </section>

      <section aria-labelledby="confianca" className={SECTION}>
        <h2 id="confianca" className="text-h2">Por que dá para confiar</h2>
        <ul className="mt-4 max-w-text list-disc space-y-2 pl-6">
          <li>A inteligência artificial só lê a fatura. Quem aponta o problema são 24 regras fixas e testadas: a mesma fatura sempre dá o mesmo resultado.</li>
          <li>
            Cada regra cita a norma: Código de Defesa do Consumidor, Regulamento Geral de Direitos do Consumidor de Serviços de Telecomunicações da Anatel (Res. 765/2023), REN ANEEL 1.000/2021 e Resolução CMN 3.919/2010. Regra cuja base legal ainda não foi conferida em fonte oficial nunca acusa cobrança indevida: só marca como suspeita.
          </li>
          <li>
            O arquivo da fatura fica só na memória durante a análise e não é guardado. Nome, CPF e endereço não são extraídos, e o resultado, sem dados pessoais, é apagado em 30 dias. A leitura é feita pelo Google Gemini.{' '}
            <Link to="/privacidade" className={LINK}>Política de privacidade</Link>
          </li>
          <li>
            O código é aberto e pode ser conferido no GitHub, com 874 testes automatizados em Rust e 347 no site.{' '}
            <a href="https://github.com/HeitorM50/humanobill" target="_blank" rel="noopener noreferrer" className={LINK}>Ver o código</a>
          </li>
        </ul>
      </section>

      <section aria-labelledby="lei" className={SECTION}>
        <h2 id="lei" className="text-h2">O que a lei garante</h2>
        <p className="mt-4 max-w-text">
          Quem paga uma cobrança indevida tem direito à devolução em dobro do que pagou, com correção monetária e juros (Código de Defesa do Consumidor, art. 42, parágrafo único). O HumanoBill calcula quanto dá para pedir de volta e prepara o texto da contestação.
        </p>
        <p className="mt-2 max-w-text text-muted">Conteúdo informativo; o HumanoBill não é orientação jurídica.</p>
      </section>

      <section aria-labelledby="problema" className={SECTION}>
        <h2 id="problema" className="text-h2">O problema é grande</h2>
        <p className="mt-4 max-w-text">
          Cobrança por serviço não contratado foi o problema de consumo nº 1 do Brasil em 2025: 286 mil reclamações, 28,7% do total registrado no ProConsumidor.{' '}
          <a
            href="https://www.gov.br/mj/pt-br/assuntos/seus-direitos/consumidor/defesadoconsumidor/Biblioteca/boletins-1/boletim_proconsumidor_sindec__2025_v8.pdf"
            target="_blank"
            rel="noopener noreferrer"
            className={LINK}
          >
            Fonte: boletim da Senacon
          </a>
        </p>
        <p className="mt-4 max-w-text">O HumanoBill é finalista do Hack Brasil 2026, na trilha Pagamentos e finanças.</p>
      </section>

      {/* Prova social: resultados agregados da pesquisa do evento (tabela completa em docs/validacao). */}
      <section aria-labelledby="pesquisa" className={SECTION}>
        <h2 id="pesquisa" className="text-h2">O que disseram as primeiras pessoas que testaram</h2>
        <p className="mt-4 max-w-text">
          Fizemos uma pesquisa rápida com 10 pessoas no Hack Brasil 2026, em 12/12/2026, depois que elas abriram uma fatura de exemplo. É uma amostra pequena, não uma pesquisa estatística.
        </p>
        <ul className="mt-4 max-w-text list-disc space-y-2 pl-6">
          <li>7 usariam o HumanoBill na próxima fatura, 2 talvez e 1 não respondeu. Ninguém disse que não usaria.</li>
          <li>9 de 10 não conferem a fatura item por item sempre: 6 conferem às vezes e 3 nunca.</li>
          <li>3 já tinham achado na fatura uma cobrança que não contrataram. Uma delas tentou pedir o dinheiro de volta e desistiu no meio.</li>
          <li>Para confiar num app assim, o que mais pesou foi ver a avaliação de outras pessoas e ter certeza de que os dados estão protegidos.</li>
        </ul>
        <p className="mt-4 max-w-text">
          <a href="https://github.com/HeitorM50/humanobill/blob/main/docs/validacao/pesquisa-2026-12-12.md" target="_blank" rel="noopener noreferrer" className={`inline-flex min-h-11.5 items-center ${LINK}`}>
            Ver os resultados completos
          </a>
        </p>
      </section>
    </>
  )
}
