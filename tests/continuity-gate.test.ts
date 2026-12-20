// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import ContinuityGate from '../app/components/recovery/ContinuityGate.vue'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
enableAutoUnmount(afterEach)
afterEach(() => vi.resetAllMocks())

it('bleibt bei einem Lesefehler gesperrt, bis der Abgleich gelingt', async () => {
  vi.mocked(invoke).mockRejectedValueOnce('Speicher prüfen.').mockResolvedValueOnce({ mode: 'productive' })
  const gate = mount(ContinuityGate)
  await flushPromises()
  expect(gate.get('[role=alert]').text()).toContain('Speicher prüfen')
  expect(gate.emitted('ready')).toBeUndefined()
  await gate.get('button').trigger('click')
  await flushPromises()
  expect(gate.emitted('ready')).toHaveLength(1)
})

it('verlangt auch ohne Fiskalbelege den unabhängigen Abgleich', async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ mode: 'hold', evidence: 'noFiscalHistory', fiscalReceipts: 0 })
    .mockResolvedValueOnce({ mode: 'productive' })
  const gate = mount(ContinuityGate)
  await flushPromises()
  expect(gate.find('textarea').exists()).toBe(false)
  expect(gate.get('button').attributes('disabled')).toBeDefined()
  expect(gate.emitted('ready')).toBeUndefined()
  await gate.get('input').setValue(true)
  await gate.get('form').trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('accept_restore', { evidence: { kind: 'noFiscalHistory' } })
  expect(gate.emitted('ready')).toHaveLength(1)
})

it('verwirft eine abgelehnte Freigabe und verlangt erneute Bestätigung', async () => {
  vi.mocked(invoke).mockResolvedValueOnce({ mode: 'hold', evidence: 'lastReceipt', fiscalReceipts: 8 })
    .mockRejectedValueOnce('Beleg nicht enthalten.')
  const gate = mount(ContinuityGate)
  await flushPromises()
  await gate.get('input').setValue(true)
  expect(gate.get('button').attributes('disabled')).toBeDefined()
  await gate.get('textarea').setValue('  fremd  ')
  await gate.get('form').trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('accept_restore', { evidence: { kind: 'lastReceipt', qrCode: 'fremd' } })
  expect(gate.emitted('ready')).toBeUndefined()
  expect(gate.get('button').attributes('disabled')).toBeDefined()
  expect(gate.get('[role=alert]').text()).toContain('nicht enthalten')
})

const legacy = {
  mode: 'legacy',
  review: {
    reason: 'noParkedReference', totalCents: 470, cardPayment: true,
    saleCount: 1, parkedOrders: 2, digest: 'abc',
    lastSale: { saleId: 7, requestId: 'bar-007', totalCents: 490, createdAt: '2026-03-01T10:00:00Z' },
    request: {
      requestId: 'karte-008', parkedOrderId: null,
      lines: [{ lineId: '1', name: 'Kornspitz', quantity: 1, extras: [] }, { lineId: '2', name: 'Ayran', quantity: 1, extras: [] }],
      payments: [{ method: 'card', amountCents: 470, tenderedCents: 470, confirmed: true }],
    },
  },
}

it('zeigt Zahlung und letzten Beleg und verbindet nur die ausdrücklich geprüften Dateien', async () => {
  vi.mocked(invoke).mockResolvedValueOnce(legacy).mockResolvedValueOnce({ mode: 'productive' })
  const gate = mount(ContinuityGate)
  await flushPromises()
  for (const text of ['Kornspitz', 'Ayran', '4,70', '4,90', 'bar-007', 'karte-008', 'nicht erneut belasten']) {
    expect(gate.text()).toContain(text)
  }
  expect(gate.get('.approve').attributes('disabled')).toBeDefined()
  await gate.get('form').trigger('submit')
  expect(invoke).toHaveBeenCalledTimes(1)
  expect(gate.emitted('ready')).toBeUndefined()
  await gate.get('input').setValue(true)
  await gate.get('form').trigger('submit')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('approve_legacy', { review: legacy.review })
  expect(gate.emitted('ready')).toHaveLength(1)
})

it('bleibt bei Abbruch und bei veralteter Freigabe gesperrt und liest vor der nächsten Prüfung neu', async () => {
  const cash = { ...legacy, review: { ...legacy.review, lastSale: null, saleCount: 0, cardPayment: false,
    request: { ...legacy.review.request, payments: [{ method: 'cash', amountCents: 470, tenderedCents: 500, confirmed: true }] },
  } }
  vi.mocked(invoke).mockResolvedValueOnce(legacy).mockResolvedValueOnce(cash)
    .mockRejectedValueOnce('Bestand geändert.').mockResolvedValueOnce(legacy)
  const gate = mount(ContinuityGate)
  await flushPromises()
  await gate.get('input').setValue(true)
  await gate.get('button[type=button]').trigger('click')
  expect(invoke).toHaveBeenCalledTimes(1)
  expect(gate.get('[role=alert]').text()).toContain('getrennt')
  await gate.get('button').trigger('click')
  await flushPromises()
  expect(gate.text()).toContain('Noch keine Belege')
  expect(gate.text()).toContain('Bargeld abgleichen')
  expect(gate.text()).toContain('5,00')
  expect(gate.get('.approve').attributes('disabled')).toBeDefined()
  await gate.get('input').setValue(true)
  await gate.get('form').trigger('submit')
  await flushPromises()
  expect(gate.get('[role=alert]').text()).toContain('Bestand geändert')
  expect(gate.find('.approve').exists()).toBe(false)
  await gate.get('button').trigger('click')
  await flushPromises()
  expect(invoke).toHaveBeenLastCalledWith('continuity', {})
  expect(gate.get('.approve').attributes('disabled')).toBeDefined()
  expect(gate.emitted('ready')).toBeUndefined()
})
