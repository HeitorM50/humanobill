import { describe, expect, it } from 'vitest'
import { analysis, finding } from '../../test/fixtures'
import type { Analysis } from '../../types/Analysis'
import { valueSummary } from './valueSummary'

describe('valueSummary: sem soma dupla (#93)', () => {
  it('dois achados suspeitos sobre os mesmos itens contam o maior', () => {
    const a: Analysis = {
      ...analysis,
      findings: [
        { ...finding, id: 'ENE-02:i1+i2', rule_id: 'ENE-02', severity: 'suspeito', item_refs: ['i1', 'i2'], amount_cents: 9920 },
        { ...finding, id: 'ENE-03:i1+i2', rule_id: 'ENE-03', severity: 'suspeito', item_refs: ['i1', 'i2'], amount_cents: 25920 },
      ],
    }
    const s = valueSummary(a)
    expect(s?.kind).toBe('suspeito')
    expect(s?.label).toBe('Para conferir')
    expect(s?.cents).toBe(25920)
  })
})
