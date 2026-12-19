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
