import { describe, expect, it } from 'vitest'
import { finding } from '../test/fixtures'
import type { Finding } from '../types/Finding'
import { dedupedTotal } from './findingsTotal'

const on = (amount_cents: number, item_refs: string[]): Finding => ({ ...finding, amount_cents, item_refs })

describe('dedupedTotal: mesma regra de deduped_total no crate rules (#93)', () => {
  it('achados com os mesmos itens contam só o maior', () => {
    // Mesmo conjunto em outra ordem e com repetição.
    expect(dedupedTotal([on(9920, ['i1', 'i2']), on(25920, ['i2', 'i1', 'i2'])])).toBe(25920)
  })

  it('itens diferentes somam', () => {
    // Conjunto que contém o outro ainda é outro conjunto.
    expect(dedupedTotal([on(1290, ['i1']), on(990, ['i2']), on(500, ['i1', 'i2'])])).toBe(2780)
  })

  it('achado sem itens conta sozinho', () => {
    expect(dedupedTotal([on(1290, []), on(1290, [])])).toBe(2580)
  })

  it('a ordem dos achados não muda o resultado', () => {
    const fs = [on(9920, ['i1', 'i2']), on(300, []), on(1290, ['i3']), on(25920, ['i2', 'i1']), on(200, [])]
    const expected = 25920 + 300 + 1290 + 200
    expect(dedupedTotal(fs)).toBe(expected)
    expect(dedupedTotal([...fs].reverse())).toBe(expected)
    expect(dedupedTotal([...fs.slice(2), ...fs.slice(0, 2)])).toBe(expected)
  })
})
