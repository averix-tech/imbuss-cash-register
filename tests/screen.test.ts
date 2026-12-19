// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import RegisterScreen from '../app/components/RegisterScreen.vue'
import { createSaleRequest, createSaleResult, type SaleRequest, type SaleResult, type ParkedOrder } from '../app/domain/register'

enableAutoUnmount(afterEach)

async function cash(screen: ReturnType<typeof setup>['screen'], twice = false) {
  await screen.get('.checkout-button').trigger('click')
  await screen.get('.quick-button').trigger('click')
  const confirm = screen.get('.confirm-button')
  await Promise.all([confirm.trigger('click'), twice && confirm.trigger('click')])
}

const bosna = createSaleRequest([{
  productId: 'bosna', name: 'Bosna', quantity: 1, unitPriceCents: 490,
  lineId: 'bosna', extras: [], note: '', vatRate: 10,
}], 'original')

function setup() {
  const saveSale = vi.fn<(request: SaleRequest) => Promise<SaleResult>>()
  const screen = mount(RegisterScreen, { props: { saveSale } })
  const checkout = screen.get('button.checkout-button')
  const add = (name: string) => screen.get(`[aria-label^="${name} hinzufügen"]`).trigger('click')
  const total = () => screen.get('.total-value').text().replace(/\s/g, '')
  return { screen, saveSale, checkout, add, total }
}

it('ändert Mengen und entfernt Artikel direkt an der Kasse', async () => {
  const { screen, checkout, add, total } = setup()
  expect(checkout.attributes('disabled')).toBeDefined()
  await add('Käsekrainer')
  await add('Ayran')
  await screen.get('[aria-label="Menge von Ayran erhöhen"]').trigger('click')
  expect(total()).toBe('€9,50')
  await screen.get('[aria-label="Menge von Ayran verringern"]').trigger('click')
  expect(total()).toBe('€7,00')
  await screen.get('[aria-label="Käsekrainer entfernen"]').trigger('click')
  expect(total()).toBe('€2,50')
  await screen.get('.clear-button').trigger('click')
  expect(total()).toBe('€0,00')
})

it('speichert bei Doppeltipp einmal und leert erst nach Bestätigung', async () => {
  const { screen, saveSale, checkout, add, total } = setup()
  let confirm!: (result: SaleResult) => void
  saveSale.mockReturnValue(new Promise(resolve => { confirm = resolve }))
  await add('Pommes')
  await cash(screen, true)
  await add('Ayran')
  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(total()).toBe('€3,80')
  expect(checkout.attributes('disabled')).toBeDefined()
  confirm(createSaleResult(saveSale.mock.calls[0]![0], 7))
  await flushPromises()
  expect(total()).toBe('€0,00')
  expect(screen.get('[role="status"]').text()).toContain('Nr. 7')
  expect(screen.find('.order-line').exists()).toBe(false)
})

it('erhält bei Fehlern Bestellung und Buchungs-ID bis zur nächsten Änderung', async () => {
  const { screen, saveSale, add, total } = setup()
  saveSale.mockRejectedValue(new Error('Speicher voll'))
  await add('Ayran')
  await cash(screen)
  await flushPromises()
  expect(screen.get('[role="alert"]').text()).toContain('Speicher voll')
  expect(total()).toBe('€2,50')
  await cash(screen)
  await flushPromises()
  await add('Pommes')
  await cash(screen)
  await flushPromises()
  const [first, retry, edited] = saveSale.mock.calls.map(([request]) => request.requestId)
  expect(retry).toBe(first)
  expect(edited).not.toBe(first)
})

it('sperrt den Verkauf bis zur erfolgreichen Speicherprüfung und zeigt Tauri-Fehlertexte', async () => {
  const recoverCheckout = vi.fn().mockRejectedValueOnce('Schreibrechte prüfen.').mockResolvedValue(null)
  const saveSale = vi.fn().mockRejectedValue('Die Datenbank ist gesperrt.')
  const screen = mount(RegisterScreen, { props: { saveSale, recoverCheckout } })
  expect(screen.find('.workspace').exists()).toBe(false)
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Schreibrechte prüfen.')
  await screen.get('.retry').trigger('click')
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Die Datenbank ist gesperrt.')
  expect(screen.find('.workspace').exists()).toBe(false)
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
})

it('setzt nach Neuladen ausschließlich den offenen Vorgang mit seiner ID fort', async () => {
  const request = bosna
  const saveSale = vi.fn().mockResolvedValue(createSaleResult(request, 1))
  const recoverCheckout = vi.fn().mockResolvedValue({ request, result: null })
  const screen = mount(RegisterScreen, { props: { saveSale, recoverCheckout } })
  await flushPromises()
  expect(screen.get('.product-button').attributes('disabled')).toBeDefined()
  expect(screen.get('.clear-button').attributes('disabled')).toBeDefined()
  expect(screen.get('.checkout-button').text()).toBe('Verkauf fortsetzen')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(saveSale).toHaveBeenCalledExactlyOnceWith(request, null)
  expect(screen.find('.order-line').exists()).toBe(false)
})

it('zeigt eine verlorene Bestätigung nach Neuladen ohne erneute Buchung', async () => {
  const saveSale = vi.fn().mockReturnValueOnce(new Promise(() => {}))
  const recoverCheckout = vi.fn().mockResolvedValueOnce(null)
  const props = { saveSale, recoverCheckout }
  const screen = mount(RegisterScreen, { props })
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  const [request] = saveSale.mock.calls[0]
  screen.unmount()
  recoverCheckout.mockResolvedValue({ request, result: createSaleResult(request, 17) })
  const reloaded = mount(RegisterScreen, { props })
  expect(reloaded.find('.product-button').exists()).toBe(false)
  await flushPromises()
  expect(reloaded.get('[role="status"]').text()).toContain('Nr. 17')
  expect(reloaded.get('.product-button').attributes('disabled')).toBeDefined()
  await reloaded.get('.checkout-button').trigger('click')
  expect(saveSale).toHaveBeenCalledTimes(1)
  await reloaded.get('.product-button').trigger('click')
  await cash(reloaded)
  expect(saveSale.mock.calls[1][1]).toBe(request.requestId)
  expect(saveSale.mock.calls[1][0].requestId).not.toBe(request.requestId)
})

it('behält bei fremder Bestätigung die eigene Bestellung und setzt nur deren Zahlung fort', async () => {
  const foreign = { request: bosna, result: createSaleResult(bosna, 12) }
  const recoverCheckout = vi.fn().mockResolvedValueOnce(null).mockResolvedValue(foreign)
  const saveSale = vi.fn().mockResolvedValueOnce(foreign.result)
    .mockImplementation((request: SaleRequest) => Promise.resolve(createSaleResult(request, 13)))
  const screen = mount(RegisterScreen, { props: { saveSale, recoverCheckout } })
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Bestätigung')
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
  expect(screen.find('[role="status"]').exists()).toBe(false)
  expect(screen.get('.checkout-button').text()).toBe('Verkauf fortsetzen')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(saveSale.mock.calls[1]).toEqual([saveSale.mock.calls[0][0], 'original'])
  expect(screen.get('[role="status"]').text()).toContain('Nr. 13')
})

it('akzeptiert bei gleicher ID keine abweichende Zahlung aus dem Journal', async () => {
  const recoverCheckout = vi.fn().mockResolvedValueOnce(null)
  const saveSale = vi.fn().mockRejectedValue('Abbruch')
  const screen = mount(RegisterScreen, { props: { saveSale, recoverCheckout } })
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  const [request] = saveSale.mock.calls[0]
  recoverCheckout.mockResolvedValueOnce({
    request: { ...request, payments: [{ ...request.payments[0], method: 'card' }] },
    result: createSaleResult(request, 9),
  }).mockResolvedValueOnce({ request: { ...request, parkedOrderId: null }, result: createSaleResult(request, 10) })
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Abweichender')
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('[role="status"]').text()).toContain('Nr. 10')
})

it('parkt Varianten, lädt neu und sichert Änderungen vor einer geteilten Zahlung', async () => {
  const db = new Map<string, ParkedOrder>()
  const storage = {
    park: vi.fn(async (order: ParkedOrder) => { db.set(order.id, order); return order }),
    listParked: async () => [...db.values()],
    listSales: vi.fn(), reverse: vi.fn(),
  }
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 5))
  const props = { saveSale, storage }
  const screen = mount(RegisterScreen, { props })
  await screen.get('.product-button').trigger('click')
  await screen.get('.edit-button').trigger('click')
  await screen.get('.extra-option').trigger('click')
  await screen.get('#line-editor-note').setValue('Scharf')
  await screen.get('.save-button').trigger('click')
  await screen.get('.product-button').trigger('click')
  await screen.get('.options').trigger('click')
  await screen.get('#order-options-note').setValue('Mittags')
  await screen.get('[data-mode="fixed"]').trigger('click')
  await screen.get('#order-options-euro').setValue('1,00')
  await screen.get('.primary-button').trigger('click')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('#parked-order-name').setValue('Tisch 2')
  await screen.get('.park-form').trigger('submit')
  await flushPromises()
  expect(screen.find('.order-line').exists()).toBe(false)
  screen.unmount()
  const second = mount(RegisterScreen, { props })
  await second.get('.park').trigger('click')
  await flushPromises()
  await second.get('.resume-button').trigger('click')
  expect(second.get('.line-note').text()).toContain('Scharf')
  expect(second.findAll('.order-line')).toHaveLength(2)
  expect(second.get('.options').text()).toContain('Mittags')
  await second.get('[aria-label="Menge von Käsekrainer erhöhen"]').trigger('click')
  await second.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(storage.park).toHaveBeenCalledTimes(2)
  expect(db.size).toBe(1)
  await second.get('[data-mode="split"]').trigger('click')
  await second.get('#payment-card-amount').setValue('3,50')
  await second.get('#payment-card-confirmed').setValue(true)
  await second.get('#payment-cash-given').setValue('20')
  await second.get('.confirm-button').trigger('click')
  await flushPromises()
  const request = saveSale.mock.calls[0]![0]
  expect(request.parkedOrderId).toBe([...db.keys()][0])
  expect(request.payments.map(p => p.amountCents)).toEqual([1000, 350])
  expect(second.get('[role="status"]').text().replace(/\s/g, '')).toContain('Rückgeld€10,00')
})

it('zeigt eine Gegenbuchung beim Original und lässt die aktuelle Bestellung beim Storno stehen', async () => {
  const sale = {
    ...bosna, ...createSaleResult(bosna, 1), createdAt: '2026-04-04T10:00:00Z',
    isReversed: false, reversedBySaleId: null, isReversal: false, reversalReason: null,
  }
  const reversed = { ...sale, isReversed: true, reversedBySaleId: 2 }
  const reversal = {
    ...sale, saleId: 2, requestId: 'storno', totalCents: -490, isReversal: true,
    reversalReason: 'Falsch erfasst', createdAt: '2026-04-04T10:03:00Z',
  }
  const storage = {
    listParked: vi.fn(), park: vi.fn(),
    listSales: vi.fn().mockResolvedValueOnce([sale]).mockResolvedValue([reversed, reversal]),
    reverse: vi.fn().mockResolvedValue(reversal),
  }
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await screen.get('.product-button').trigger('click')
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.storno-button').trigger('click')
  await screen.get('#storno-reason').setValue('Falsch erfasst')
  await screen.get('.confirm-storno').trigger('click')
  await flushPromises()
  expect(storage.reverse).toHaveBeenCalledExactlyOnceWith(expect.any(String), { saleId: 1, reason: 'Falsch erfasst' })
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
  await screen.get('.history').trigger('click')
  await flushPromises()
  expect(screen.findAll('.sale-card')).toHaveLength(1)
  expect(screen.find('.storno-button').exists()).toBe(false)
  const info = screen.get('[data-sale-id="1"] .reversal-info').text().replace(/\s/g, '')
  expect(info).toContain('StornoNr.2')
  expect(info).toContain('-€4,90')
  expect(info).toContain('Falscherfasst')
})
