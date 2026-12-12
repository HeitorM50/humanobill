import type { Finding } from '../types/Finding'

/**
 * Total de achados sem contar duas vezes as mesmas cobranças. Espelha `deduped_total` do
 * crate rules (crates/rules/src/lib.rs): regras diferentes podem apontar os mesmos itens da
 * fatura (na energia-1, ENE-02 e ENE-03 apontam i1 e i2), e somar as duas daria mais que
 * essas cobranças valem. Agrupa pelo conjunto de `item_refs` e conta só o maior valor de cada
 * grupo; achado sem `item_refs` conta sozinho.
 */
export function dedupedTotal(findings: Finding[]): number {
  const groups = new Map<string, number>()
  let loose = 0
  for (const f of findings) {
    const key = [...new Set(f.item_refs)].sort()
    if (key.length === 0) {
      loose += f.amount_cents
      continue
    }
    // JSON evita colisão entre ids que contenham o separador.
    const k = JSON.stringify(key)
    groups.set(k, Math.max(groups.get(k) ?? -Infinity, f.amount_cents))
  }
  let total = loose
  for (const v of groups.values()) total += v
  return total
}
