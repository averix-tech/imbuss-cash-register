// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import RegisterScreen from '../app/components/RegisterScreen.vue'
import TerminalSettings from '../app/components/payments/TerminalSettings.vue'
import type { TerminalState } from '../app/components/payments/types'
import { createSaleRequest, createSaleResult, type SaleRequest } from '../app/domain/register'

enableAutoUnmount(afterEach)
afterEach(() => vi.useRealTimers())

function state(status: TerminalState['status'], provider: TerminalState['provider'] = 'stripe'): TerminalState {
  return { provider, status, message: '', reference: '' }
}

function ledger() {
  const terminal = {
    charge: vi.fn(), refund: vi.fn(), reconcile: vi.fn(), config: vi.fn(), test: vi.fn(), configure: vi.fn(), pair: vi.fn(),
  }
  return {
    terminal,
    reserve: vi.fn(async (r: SaleRequest) => r.requestId),
    confirmCard: vi.fn(), release: vi.fn(), park: vi.fn(), listParked: vi.fn(),
    listSales: vi.fn(), reverse: vi.fn(), confirmRefund: vi.fn(), discard: vi.fn(),
  }
}

const request = createSaleRequest([{
  productId: 'bosna', name: 'Bosna', quantity: 1, unitPriceCents: 490,
  lineId: 'bosna', extras: [], note: '', vatRate: 10,
}], 'original', [{ method: 'card', amountCents: 490, tenderedCents: 490, confirmed: true }])

async function checkout(split = false) {
  const storage = ledger()
  storage.terminal.config.mockResolvedValue({ provider: 'stripe' })
  const saveSale = vi.fn(async (order: SaleRequest) => createSaleResult(order, 2))
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await screen.get('.product-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await screen.get(split ? '[data-mode="split"]' : '[data-mode="card"]').trigger('click')
  if (split) {
    await screen.get('#payment-card-amount').setValue('1,50')
    await screen.get('.quick-button').trigger('click')
  }
  return { storage, screen, saveSale, charge: storage.terminal.charge }
}

it.each([false, true])('startet erst nach Sicherung und wartet bei Mischzahlung auf Bargeld (%s)', async split => {
  vi.useFakeTimers()
  const { storage, screen, saveSale, charge } = await checkout(split)
  charge.mockResolvedValueOnce(state('new')).mockResolvedValueOnce(state('pending')).mockResolvedValueOnce(state('succeeded'))
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  const reserved = storage.reserve.mock.calls[0]![0]
  expect(storage.reserve).toHaveBeenCalledBefore(charge)
  expect(charge.mock.calls).toEqual([[reserved.requestId, 'status'], [reserved.requestId, 'start']])
  expect(reserved.payments.find(p => p.method === 'card')?.amountCents).toBe(split ? 150 : 450)
  expect(screen.find('#payment-card-confirmed').exists()).toBe(false)
  expect(saveSale).not.toHaveBeenCalled()
  await vi.advanceTimersByTimeAsync(2100)
  expect(charge).toHaveBeenLastCalledWith(reserved.requestId, 'poll')
  if (split) {
    expect(saveSale).not.toHaveBeenCalled()
    await screen.get('.settle').trigger('click')
  }
  await flushPromises()
  expect(saveSale).toHaveBeenCalledOnce()
  expect(storage.confirmCard).not.toHaveBeenCalled()
})

it('startet nach Neustart keine zweite Zahlung und gibt erst nach Abbruch frei', async () => {
  const storage = ledger()
  const saveSale = vi.fn()
  storage.terminal.charge.mockResolvedValueOnce(state('pending')).mockResolvedValueOnce(state('cancelled'))
  const recoverCheckout = async () => ({ request, reserved: true, result: null })
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(storage.terminal.charge).toHaveBeenCalledExactlyOnceWith(request.requestId, 'status')
  await screen.findAll('.terminal button').find(button => button.text().includes('abbrechen'))!.trigger('click')
  await flushPromises()
  expect(storage.terminal.charge).toHaveBeenLastCalledWith(request.requestId, 'cancel')
  expect(storage.release).not.toHaveBeenCalled()
  await screen.get('.terminal button').trigger('click')
  expect(storage.release).toHaveBeenCalledExactlyOnceWith(request.requestId)
  expect(saveSale).not.toHaveBeenCalled()
})

it('fordert nach IPC-Fehler nur den lokalen Status an und verlangt bei unklarem ZVT-Ergebnis einen Nachweis', async () => {
  const { screen, saveSale, charge, storage } = await checkout()
  charge.mockResolvedValueOnce(state('new', 'hobex')).mockRejectedValueOnce('Verbindung verloren').mockResolvedValueOnce(state('unknown', 'hobex'))
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  await screen.get('.terminal button').trigger('click')
  await flushPromises()
  expect(charge.mock.calls.map(call => call[1])).toEqual(['status', 'start', 'status'])
  await screen.get('.terminal button').trigger('click')
  await screen.get('[value="paid"]').setValue()
  expect(screen.get('.terminal button').attributes('disabled')).toBeDefined()
  expect(saveSale).not.toHaveBeenCalled()
  await screen.get('.terminal input:not([type])').setValue('Beleg 1234')
  storage.terminal.reconcile.mockResolvedValue(state('succeeded', 'hobex'))
  await screen.get('.terminal button').trigger('click')
  await flushPromises()
  expect(storage.terminal.reconcile).toHaveBeenCalledExactlyOnceWith(charge.mock.calls[0]![0], 'Beleg 1234', true)
  expect(saveSale).toHaveBeenCalledOnce()
})

it('fordert nach Storno die Erstattung für die Gegenbuchung an', async () => {
  const storage = ledger()
  storage.listSales.mockResolvedValue({ sales: [{
    ...request, ...createSaleResult(request, 1), createdAt: '2026-04-04T10:00:00Z',
    isReversed: false, reversedBySaleId: null, isReversal: false, reversalReason: null, terminal: state('succeeded'),
  }], hasMore: false })
  storage.reverse.mockImplementation(async requestId => ({ requestId, saleId: 2, totalCents: -490, changeCents: 0 }))
  storage.terminal.refund.mockResolvedValue(state('refunded'))
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.storno-button').trigger('click')
  expect(screen.text()).toContain('Karte automatisch erstatten')
  await screen.get('#storno-reason').setValue('Falsch erfasst')
  await screen.get('.confirm-storno').trigger('click')
  await flushPromises()
  expect(storage.terminal.refund).toHaveBeenCalledExactlyOnceWith(2, 'refund')
  expect(storage.confirmRefund).not.toHaveBeenCalled()
  expect(screen.text()).toContain('Karte erstattet')
})

it('koppelt Stripe mit Standort und erlaubt im Testmodus keine Aktivierung', async () => {
  const api = ledger().terminal
  api.config.mockResolvedValue({ provider: 'manual', merchant: '', terminal: '', test: false })
  api.pair.mockResolvedValue('tmr_123')
  const settings = mount(TerminalSettings, { props: { api } })
  await flushPromises()
  expect(settings.findAll('.choices button')).toHaveLength(5)
  await settings.get('.choices button:nth-child(3)').trigger('click')
  await settings.get('[placeholder="acct_…"]').setValue('acct_123')
  await settings.get('[placeholder="tml_…"]').setValue('tml_123')
  await settings.get('details label:nth-child(3) input').setValue('code')
  await settings.get('details button').trigger('click')
  await flushPromises()
  expect(api.pair).toHaveBeenCalledExactlyOnceWith({ provider: 'stripe', merchant: 'acct_123', terminal: '', test: false }, 'code', 'tml_123')
  expect((settings.get('[placeholder="tmr_…"]').element as HTMLInputElement).value).toBe('tmr_123')
  await settings.get('[type=checkbox]').setValue(true)
  expect(settings.get('.primary').attributes('disabled')).toBeDefined()
  expect(settings.find('details').exists()).toBe(false)
})

it('lässt Barzahlung bei nicht lesbarer Terminaleinstellung weiterhin zu', async () => {
  const storage = ledger()
  storage.terminal.config.mockRejectedValue('Nicht verfügbar')
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await screen.get('.product-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  await screen.get('[data-mode="card"]').trigger('click')
  expect(screen.get('.confirm-button').attributes('disabled')).toBeDefined()
  await screen.get('[data-mode="cash"]').trigger('click')
  await screen.get('.quick-button').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  expect(storage.reserve).toHaveBeenCalledOnce()
  expect(storage.terminal.charge).not.toHaveBeenCalled()
  expect(screen.get('.settle').text()).toContain('Bargeld erhalten')
})

it('setzt eine genehmigte Zahlung nach einem Neustart ohne erneuten Start fort', async () => {
  const storage = ledger()
  storage.terminal.charge.mockResolvedValue(state('succeeded'))
  const saveSale = vi.fn(async (order: SaleRequest) => createSaleResult(order, 2))
  const recoverCheckout = async () => ({ request, reserved: true, cardConfirmed: true, result: null })
  mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(storage.terminal.charge).toHaveBeenCalledExactlyOnceWith(request.requestId, 'status')
  expect(saveSale).toHaveBeenCalledExactlyOnceWith(request, null)
})

it.each([
  ['stripe', ['Stripe Terminal', 'Karte manuell', 'Kassieren']],
  ['manual', ['Karte', 'Kassieren']],
] as const)('zeigt die Kartentasten vor Kassieren für %s', async (provider, labels) => {
  const storage = ledger()
  storage.terminal.config.mockResolvedValue({ provider })
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await flushPromises()
  expect(screen.find('.direct-card').exists()).toBe(false)
  await screen.get('.product-button').trigger('click')
  expect(screen.findAll('.checkout-actions button').map(button => button.text())).toEqual(labels)
  expect(screen.find('.checkout-actions br').exists()).toBe(false)
  expect(screen.find('.checkout-button svg').exists()).toBe(true)
})

it.each(['manual', 'terminal'] as const)('reserviert die ganze Summe direkt mit %s', async mode => {
  const storage = ledger()
  storage.terminal.config.mockResolvedValue({ provider: 'stripe' })
  storage.terminal.charge.mockResolvedValue(mode === 'manual' ? state('manual', 'manual') : state('pending'))
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await screen.get('.card-' + mode).trigger('click')
  await flushPromises()
  expect(storage.reserve).toHaveBeenCalledWith(expect.objectContaining({
    payments: [expect.objectContaining({ method: 'card', amountCents: 450, confirmed: false })],
  }), null, mode)
  expect(screen.find('#payment-card-confirmed').exists()).toBe(mode === 'manual')
})

it('lässt einen manuellen Kartenanteil bei angebundenem Leser zu', async () => {
  const { storage, screen, charge } = await checkout(true)
  charge.mockResolvedValue(state('manual', 'manual'))
  await screen.get('.card-modes button:last-child').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  expect(storage.reserve).toHaveBeenCalledWith(expect.anything(), null, 'manual')
  expect(charge).toHaveBeenCalledTimes(1)
  expect(screen.find('#payment-card-confirmed').exists()).toBe(true)
})
