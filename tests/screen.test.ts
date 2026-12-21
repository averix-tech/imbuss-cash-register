// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import { DEVICE_TIMEOUTS, type DeviceConfig } from '../app/components/devices/types'
import RegisterScreen from '../app/components/RegisterScreen.vue'
import { createDefaultCatalog, type Catalog } from '../app/domain/catalog'
import { createSaleRequest, createSaleResult, type SaleRequest, type SaleResult, type ParkedOrder } from '../app/domain/register'
import type { OperationsStorage, Shift } from '../app/components/operations/types'
import type { FiscalStatus, FiscalStorage } from '../app/components/fiscal/types'

enableAutoUnmount(afterEach)

function ledger() {
  return {
    reserve: vi.fn(async (r: SaleRequest) => r.requestId),
    confirmCard: vi.fn(), release: vi.fn(), park: vi.fn(), listParked: vi.fn(),
    listSales: vi.fn(), reverse: vi.fn(), confirmRefund: vi.fn(), discard: vi.fn(),
  }
}


async function cash(screen: ReturnType<typeof setup>['screen'], twice = false) {
  await screen.get('.checkout-button').trigger('click')
  await screen.get('.quick-button').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  const confirm = screen.get('.settle')
  await Promise.all([confirm.trigger('click'), twice && confirm.trigger('click')])
}

const bosna = createSaleRequest([{
  productId: 'bosna', name: 'Bosna', quantity: 1, unitPriceCents: 490,
  lineId: 'bosna', extras: [], note: '', vatRate: 10,
}], 'original')

function setup() {
  const saveSale = vi.fn<(request: SaleRequest) => Promise<SaleResult>>()
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale } })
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
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale, recoverCheckout } })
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
  expect(screen.get('[role="alertdialog"]').text()).toContain('Gesicherte Zahlung fehlt')
  recoverCheckout.mockResolvedValueOnce({ request: saveSale.mock.calls[0][0], result: null })
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
})

it('setzt nach Neuladen ausschließlich den offenen Vorgang mit seiner ID fort', async () => {
  const request = bosna
  const saveSale = vi.fn().mockResolvedValue(createSaleResult(request, 1))
  const recoverCheckout = vi.fn().mockResolvedValue({ request, result: null })
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale, recoverCheckout } })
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
  const props = { storage: ledger(), saveSale, recoverCheckout }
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
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale, recoverCheckout } })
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
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale, recoverCheckout } })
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
    ...ledger(),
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
  await second.get('#payment-cash-given').setValue('20')
  await second.get('.confirm-button').trigger('click')
  await flushPromises()
  expect(second.get('.settle').attributes('disabled')).toBeDefined()
  await second.get('#payment-card-confirmed').setValue(true)
  await flushPromises()
  await second.get('.settle').trigger('click')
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
    ...ledger(),
    listParked: vi.fn(), park: vi.fn(),
    listSales: vi.fn().mockResolvedValueOnce({ sales: [sale], hasMore: false }).mockResolvedValue({ sales: [reversed, reversal], hasMore: false }),
    reverse: vi.fn(async (requestId: string) => ({ ...reversal, requestId })),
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

it('gleicht eine verlorene Parkantwort vor der nächsten Zahlung anhand der gebundenen ID ab', async () => {
  const storage = ledger()
  let saved: ParkedOrder
  storage.park.mockImplementation(async (order: ParkedOrder) => {
    saved = { ...order, lines: order.lines.map(line => Object.fromEntries(Object.entries(line).reverse()) as typeof line) }
    throw new Error('Antwort verloren')
  })
  storage.listParked.mockResolvedValueOnce([]).mockRejectedValueOnce('Lesefehler').mockImplementation(async () => [saved])
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 5))
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await screen.get('.product-button').trigger('click')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('#parked-order-name').setValue('Anton')
  await screen.get('.park-form').trigger('submit')
  await flushPromises()
  expect(screen.find('.workspace').exists()).toBe(false)
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.find('.workspace').exists()).toBe(false)
  await screen.get('.retry').trigger('click')
  await flushPromises()
  await cash(screen)
  expect(saveSale.mock.calls[0]![0].parkedOrderId).toBe(saved!.id)
  expect(storage.reserve.mock.calls[0]![0].parkedOrderId).toBe(saved!.id)
})

it('sichert den Kartenbetrag vor Terminalzahlung und erlaubt Änderungen nur nach Klärung', async () => {
  const storage = ledger()
  const saveSale = vi.fn()
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await screen.get('.product-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await screen.get('[data-mode="card"]').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  const req = storage.reserve.mock.calls[0]![0]
  expect(req.payments[0]).toMatchObject({ method: 'card', confirmed: false, amountCents: 450 })
  await screen.get('#payment-card-confirmed').setValue(true)
  await flushPromises()
  expect(storage.confirmCard).toHaveBeenCalledWith(req.requestId)
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(screen.text()).toContain('rückerstatten')
  expect(screen.find('[data-mode="cash"]').exists()).toBe(false)
  expect(screen.get('.product-button').attributes('disabled')).toBeDefined()
  expect(screen.get('.release').attributes('disabled')).toBeDefined()
  screen.unmount()
  const recoverCheckout = async () => ({ request: req, result: null, reserved: true, cardConfirmed: true })
  const restart = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(restart.text()).toContain('Terminalzahlung bestätigt')
  await restart.get('.resolve').trigger('click')
  await restart.get('input[type="checkbox"]').setValue(true)
  await restart.get('.release').trigger('click')
  await flushPromises()
  expect(storage.release).toHaveBeenCalledWith(req.requestId)
  expect(saveSale).not.toHaveBeenCalled()
  expect(restart.get('.order-line').text()).toContain('Käsekrainer')
})

it('behält nach Storno-Antwortverlust die Buchungs-ID und prüft die Gegenbuchungssumme', async () => {
  const storage = ledger()
  storage.listSales.mockResolvedValue({ sales: [{ ...bosna, ...createSaleResult(bosna, 1), createdAt: '2026-04-04T10:00:00Z' }], hasMore: false })
  storage.reverse.mockRejectedValueOnce('Übertragung').mockImplementationOnce(async (requestId: string) =>
    ({ requestId, saleId: 2, totalCents: -491, changeCents: 0 }))
    .mockImplementation(async (requestId: string) => ({ requestId, saleId: 2, totalCents: -490, changeCents: 0 }))
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.storno-button').trigger('click')
  await screen.get('#storno-reason').setValue('Fehler')
  await screen.get('.confirm-storno').trigger('click')
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Stornobestätigung')
  await screen.get('.confirm-storno').trigger('click')
  await flushPromises()
  expect(new Set(storage.reverse.mock.calls.map(args => args[0])).size).toBe(1)
  expect(screen.get('[role="status"]').text()).toContain('Gegenbuchung Nr. 2')
})

it('liest den Verlauf seitenweise und aktualisiert nach einer Kartenerstattung dieselbe Seite', async () => {
  const storage = ledger()
  let confirmed = false
  const sale = {
    ...bosna, ...createSaleResult(bosna, 1), createdAt: '2026-04-04T10:00:00Z',
    payments: [{ ...bosna.payments[0], method: 'card' }],
  }
  storage.listSales.mockImplementation(async (before?: number) => before === undefined
    ? { sales: [{ ...sale, saleId: 31, isReversed: false }], hasMore: true }
    : {
        sales: [{ ...sale, isReversed: true, reversedBySaleId: 32, reversal: {
          saleId: 32, createdAt: sale.createdAt, reason: 'Retour', totalCents: -490,
          cardRefundCents: 490, cardRefundConfirmed: confirmed,
        } }],
        hasMore: false,
      })
  storage.confirmRefund.mockRejectedValueOnce('Fehler').mockImplementation(async () => { confirmed = true })
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.pager-next').trigger('click')
  await flushPromises()
  expect(storage.listSales).toHaveBeenLastCalledWith(31)
  await screen.get('.refund-button').trigger('click')
  await screen.get('.refund-check input').setValue(true)
  await screen.get('.confirm-refund').trigger('click')
  await flushPromises()
  expect(screen.get('.refund-card').text()).toContain('Fehler')
  await screen.get('.confirm-refund').trigger('click')
  await flushPromises()
  expect(storage.confirmRefund).toHaveBeenLastCalledWith(32)
  expect(storage.listSales).toHaveBeenLastCalledWith(31)
  expect(screen.find('.refund-state--done').exists()).toBe(true)
  await screen.get('.pager-previous').trigger('click')
  await flushPromises()
  expect(screen.get('.sale-card').text()).toContain('Nr. 31')
})

it('entfernt die aktuell geladene Parkbestellung nach Bestätigung ohne Verkauf', async () => {
  const storage = ledger()
  storage.listParked.mockResolvedValue([{ ...bosna, name: 'Test', id: 'test-1' }])
  const saveSale = vi.fn()
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.discard-button').trigger('click')
  expect(storage.discard).not.toHaveBeenCalled()
  await screen.get('.confirm-discard-button').trigger('click')
  await flushPromises()
  expect(storage.discard).toHaveBeenCalledExactlyOnceWith('test-1')
  expect(screen.find('.order-line').exists()).toBe(false)
  expect(saveSale).not.toHaveBeenCalled()
})

it('zeigt vor erfolgreicher Reservierung bei Journalfehler keine Zahlungsbestätigung', async () => {
  const storage = ledger()
  storage.reserve.mockRejectedValue(new Error('Journal gesperrt'))
  const saveSale = vi.fn()
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout: async () => null } })
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await screen.get('[data-mode="card"]').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Journal gesperrt')
  expect(screen.find('#payment-card-confirmed').exists()).toBe(false)
  expect(saveSale).not.toHaveBeenCalled()
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
})

it('verkauft neue Tasten mit dem gespeicherten Artikel, Extra und passendem Steuersatz', async () => {
  let catalog = createDefaultCatalog()
  const storage = {
    ...ledger(),
    getCatalog: vi.fn(async () => catalog),
    saveCatalog: vi.fn(async (next: Catalog) => {
      catalog = { ...next, revision: next.revision + 1 }
      throw new Error('Antwort nach Commit verloren')
    }),
  }
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 5))
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await flushPromises()
  await screen.get('.catalog').trigger('click')
  await screen.get('.add-product').trigger('click')
  await screen.get('#cm-name').setValue('Grillteller')
  await screen.get('#cm-price').setValue('8,90')
  await screen.get('#cm-button-label').setValue('Grillmix')
  await screen.findAll('[aria-labelledby="cm-vat-extras"] button')[2]!.trigger('click')
  await screen.get('.add-extra').trigger('click')
  await screen.get('.extra-name-input').setValue('Mais')
  await screen.get('[aria-label="Aufpreis von Extra 1"]').setValue('1,10')
  await screen.get('.save-button').trigger('click')
  await flushPromises()
  expect(storage.saveCatalog).toHaveBeenCalledTimes(1)
  expect(storage.getCatalog).toHaveBeenCalledTimes(2)
  await screen.get('[aria-label^="Grillmix hinzufügen"]').trigger('click')
  expect(screen.get('.order-line').text()).toContain('10 % USt')
  await screen.get('.edit-button').trigger('click')
  await screen.get('.extra-option').trigger('click')
  await screen.get('.save-button').trigger('click')
  expect(screen.get('.order-line').text()).toContain('20 % USt')
  await cash(screen)
  const request = saveSale.mock.calls[0]![0]
  expect(request.lines[0]).toMatchObject({
    name: 'Grillteller', unitPriceCents: 890, vatRate: 20,
    extras: [{ name: 'Mais', priceCents: 110 }],
  })
  expect(request.payments[0]?.amountCents).toBe(1000)
})

it('erhält archivierte Parkpositionen mit alten Extras und verhindert Verlust neuer Positionen', async () => {
  const catalog = createDefaultCatalog()
  const product = catalog.products.find(p => p.productId === 'bosna')!
  const old = { ...bosna.lines[0]!, extras: [{ ...product.extras[0]! }] }
  product.extras[0]!.priceCents += 300
  product.archived = true
  const order = { id: 'gast', name: 'Otto', lines: [old], note: '', discountCents: 0 }
  const storage = { ...ledger(), getCatalog: async () => catalog }
  storage.listParked.mockResolvedValue([order])
  storage.park.mockImplementation(async (updated: ParkedOrder) => updated)
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 1))
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await flushPromises()
  expect(screen.find('[aria-label^="Bosna hinzufügen"]').exists()).toBe(false)
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  expect(screen.get('.tap-shield').exists()).toBe(true)
  expect(screen.get('[aria-label$="erhöhen"]').attributes('disabled')).toBeDefined()
  await screen.get('.edit-button').trigger('click')
  expect(screen.get('.extra-option').attributes('disabled')).toBeDefined()
  await screen.get('textarea').setValue('Ohne Zwiebel')
  await screen.get('.save-button').trigger('click')
  await screen.get('.product-button').trigger('click')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.discard-button').trigger('click')
  expect(screen.get('.discard-card').text()).toContain('ungespeicherte Änderungen')
  expect(screen.get('.confirm-discard-button').attributes('disabled')).toBeDefined()
  await screen.get('.cancel-discard').trigger('click')
  await screen.get('.dialog-head .icon-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(storage.park.mock.calls[0]![0].lines[0]).toEqual({ ...old, note: 'Ohne Zwiebel' })
  expect(storage.park.mock.calls[0]![0].lines).toHaveLength(2)
  expect(storage.discard).not.toHaveBeenCalled()
})

it('überschreibt bei einem Katalogfehler keinen Entwurf mit der letzten Verkaufsbestätigung', async () => {
  const catalog = createDefaultCatalog()
  const storage = {
    ...ledger(),
    getCatalog: vi.fn().mockResolvedValueOnce(catalog).mockRejectedValueOnce('Lesefehler').mockResolvedValue(catalog),
    saveCatalog: vi.fn().mockRejectedValue('Schreibfehler'),
  }
  const recoverCheckout = async () => ({ request: bosna, result: createSaleResult(bosna, 12) })
  const screen = mount(RegisterScreen, { props: { storage, recoverCheckout, saveSale: vi.fn() } })
  await flushPromises()
  await screen.get('.checkout-button').trigger('click')
  await screen.get('.product-button').trigger('click')
  await screen.get('.catalog').trigger('click')
  expect(screen.get('.blocked-notice').text()).toContain('parken oder kassieren')
  expect(screen.get('#cm-price').attributes('disabled')).toBeDefined()
  expect(storage.saveCatalog).not.toHaveBeenCalled()
  await screen.get('#cm-button-label').setValue('Käse')
  await screen.get('.save-button').trigger('click')
  await flushPromises()
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
  expect(screen.get('.checkout-button').text()).toBe('Kassieren')
})

it('fasst eine umbenannte Parkposition nicht mit neuen Artikeln zum gleichen Preis zusammen', async () => {
  const catalog = createDefaultCatalog()
  catalog.products.find(p => p.productId === 'bosna')!.name = 'Neue Bosna'
  const storage = { ...ledger(), getCatalog: async () => catalog }
  storage.listParked.mockResolvedValue([{ ...bosna, name: 'Otto', id: 'alt' }])
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await flushPromises()
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  await screen.get('[aria-label^="Neue Bosna hinzufügen"]').trigger('click')
  expect(screen.findAll('.line-title strong').map(node => node.text())).toEqual(['Bosna', 'Neue Bosna'])
})

it('behält bei ausbleibender Katalogantwort und Lesefehler den Entwurf bis zur Wiederholung', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  try {
    const before = createDefaultCatalog()
    const hanging = new Promise<Catalog>(() => {})
    const storage = {
      ...ledger(),
      getCatalog: vi.fn().mockResolvedValueOnce(before).mockReturnValueOnce(hanging).mockResolvedValue(before),
      saveCatalog: vi.fn().mockReturnValueOnce(hanging).mockImplementation(async (c: Catalog) => ({ ...c, revision: 1 })),
    }
    const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
    await flushPromises()
    await screen.get('.catalog').trigger('click')
    await screen.get('#cm-name').setValue('Tagesangebot')
    await screen.get('.save-button').trigger('click')
    await vi.advanceTimersByTimeAsync(11000)
    expect(screen.get('.retry').attributes('disabled')).toBeUndefined()
    await screen.get('.retry').trigger('click')
    await flushPromises()
    expect((screen.get('#cm-name').element as HTMLInputElement).value).toBe('Tagesangebot')
    expect(screen.get('.save-button').attributes('disabled')).toBeUndefined()
    await screen.get('.save-button').trigger('click')
    await flushPromises()
    expect(screen.get('.product-button').text()).toContain('Tagesangebot')
    expect(storage.saveCatalog).toHaveBeenCalledTimes(2)
  } finally {
    vi.useRealTimers()
  }
})

it('erhält Park-ID, Notiz und Rabatt beim vollständigen Positionsaustausch bis zur Zahlung', async () => {
  const catalog = createDefaultCatalog()
  catalog.products.find(p => p.productId === 'bosna')!.unitPriceCents = 590
  const order = { id: 'alt', name: 'Otto', lines: bosna.lines, note: 'Abholung', discountCents: 55 }
  const storage = { ...ledger(), getCatalog: async () => catalog }
  storage.listParked.mockResolvedValue([order])
  storage.park.mockImplementation(async (updated: ParkedOrder) => updated)
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 5))
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await flushPromises()
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  await screen.get('.remove-button').trigger('click')
  expect(screen.get('#order-heading').text()).toBe('Otto')
  expect(screen.get('.checkout-button').attributes('disabled')).toBeDefined()
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  await screen.get('.quick-button').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  await screen.get('.settle').trigger('click')
  await flushPromises()
  expect(storage.park.mock.calls[0]![0]).toMatchObject({ id: 'alt', discountCents: 55, note: 'Abholung' })
  expect(saveSale.mock.calls[0]![0]).toMatchObject({
    parkedOrderId: 'alt', discountCents: 55, note: 'Abholung', payments: [{ amountCents: 535 }],
    lines: [{ name: 'Bosna', unitPriceCents: 590 }],
  })
})

// Sechs Dürüm (39,00 €) mit 7 € Rabatt: Ersatz durch zwei Bosna ergibt 9,80 € − 7,00 € = 2,80 €.
function discountedDuerumOrder() {
  const duerum = { productId: 'duerum', name: 'Dürüm', unitPriceCents: 650, vatRate: 10, note: '' }
  const order: ParkedOrder = {
    id: 'park-duerum-7', name: 'Firma Huber', note: 'Abholung 12:30', discountCents: 700,
    lines: [
      { ...duerum, lineId: 'd-mild', quantity: 4, extras: [] },
      { ...duerum, lineId: 'd-scharf', quantity: 2, extras: [{ id: 'scharf', name: 'Scharf', priceCents: 0 }] },
    ],
  }
  const db = new Map<string, ParkedOrder>([[order.id, order]])
  const storage = {
    ...ledger(),
    listParked: vi.fn(async () => [...db.values()]),
    park: vi.fn(async (updated: ParkedOrder) => { db.set(updated.id, updated); return updated }),
  }
  const saveSale = vi.fn(async (request: SaleRequest) => {
    if (request.parkedOrderId) db.delete(request.parkedOrderId)
    return createSaleResult(request, 77)
  })
  return { order, db, storage, saveSale }
}

async function resumeDiscountedDuerum() {
  const fixture = discountedDuerumOrder()
  const screen = mount(RegisterScreen, { props: { storage: fixture.storage, saveSale: fixture.saveSale } })
  await flushPromises()
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('[data-parked-id="park-duerum-7"] .resume-button').trigger('click')
  await flushPromises()
  expect(screen.get('#order-heading').text()).toBe('Firma Huber')
  expect(screen.findAll('.order-line')).toHaveLength(2)
  return { ...fixture, screen }
}

async function openDiscountedDuerum() {
  const fixture = await resumeDiscountedDuerum()
  const { screen } = fixture
  // Alle bisherigen Positionen über die Oberfläche entfernen.
  for (let i = 0; i < 2; i++) await screen.get('.remove-button').trigger('click')
  await flushPromises()
  expect(screen.find('.order-line').exists()).toBe(false)
  expect(screen.get('#order-heading').text()).toBe('Firma Huber')
  expect(screen.text().replace(/\s/g, '')).toContain('NotizundRabatt(€7,00)bleibenerhalten')
  const add = async (name: string) => {
    await screen.get(`[aria-label^="${name} hinzufügen"]`).trigger('click')
    await flushPromises()
  }
  const total = () => screen.get('.total-value').text().replace(/\s/g, '')
  return { ...fixture, add, total }
}

it('behält geänderte Notiz und Rabatt beim Abbrechen der Wiederaufnahme ohne Positionen', async () => {
  const { screen, storage } = await resumeDiscountedDuerum()
  await screen.get('.checkout .options').trigger('click')
  await screen.get('#order-options-note').setValue('Abholung 14:00')
  await screen.get('#order-options-euro').setValue('6,00')
  await screen.get('.dialog-actions .primary-button').trigger('click')
  for (let i = 0; i < 2; i++) await screen.get('.remove-button').trigger('click')
  await screen.get('.park').trigger('click')
  await flushPromises()
  expect(screen.get('.park-form button').attributes('disabled')).toBeDefined()
  await screen.get('.resume-button').trigger('click')
  const hint = screen.get('#parked-conflict-hint').text()
  expect(hint).toContain('Notiz und Rabatt')
  expect(hint).toContain('Ersatzartikel')
  await screen.get('.conflict .secondary-button').trigger('click')
  await screen.get('.dialog-actions .secondary-button').trigger('click')
  expect(screen.find('.order-line').exists()).toBe(false)
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  const options = screen.get('.checkout .options')
  expect(options.text()).toContain('Abholung 14:00')
  expect(options.text().replace(/\s/g, '')).toContain('−€6,00')
  expect(screen.get('.checkout-button').attributes('disabled')).toBeDefined()
  expect(storage.park).not.toHaveBeenCalled()
  expect(storage.discard).not.toHaveBeenCalled()
})

it('erklärt die Rabattsperre beim Wechsel und setzt Verwerfen nach bestätigter Wiederaufnahme zurück', async () => {
  const { screen, add, total } = await openDiscountedDuerum()
  await add('Bosna')
  await screen.get('.clear-button').trigger('click')
  expect(screen.get('.clear-button').text()).toBe('Verwerfen')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  const hint = screen.get('#parked-conflict-hint').text()
  expect(hint).toContain('Abbrechen')
  expect(hint).toContain('verringern Sie den Rabatt')
  expect(hint).not.toContain('Parken Sie')
  await screen.get('.conflict .danger-button').trigger('click')
  expect(total()).toBe('€32,00')
  expect(screen.get('.clear-button').text()).toBe('Leeren')
  expect(screen.find('.clear-warning').exists()).toBe(false)
})

/** Kassieren und Aktualisieren der Parkbestellung bleiben ohne Schreibvorgang gesperrt. */
async function expectNoSaveOrCheckout(screen: ReturnType<typeof mount>, storage: ReturnType<typeof discountedDuerumOrder>['storage'], saveSale: ReturnType<typeof discountedDuerumOrder>['saveSale'], label: string) {
  const checkout = screen.get('.checkout-button')
  expect(screen.get('.total-value').text()).toBe('Rabatt prüfen')
  expect(screen.get('.discount-warning').text()).toContain('Rabatt verringern')
  expect(checkout.attributes('disabled'), label).toBeDefined()
  await checkout.trigger('click')
  await flushPromises()
  expect(screen.find('.confirm-button').exists(), label).toBe(false)
  await screen.get('.park').trigger('click')
  await flushPromises()
  const update = screen.get('.park-form button[type="submit"]')
  expect(screen.get('.park-blocked').text()).toContain('Rabatt verringern')
  expect(update.text(), label).toContain('Aktualisieren')
  expect(update.attributes('disabled'), label).toBeDefined()
  await screen.get('.park-form').trigger('submit')
  await flushPromises()
  await screen.get('.dialog-head .icon-button').trigger('click')
  await flushPromises()
  expect(screen.find('.park-form').exists(), label).toBe(false)
  expect(storage.park, label).not.toHaveBeenCalled()
  expect(storage.reserve, label).not.toHaveBeenCalled()
  expect(saveSale, label).not.toHaveBeenCalled()
}

it('ersetzt sechs Dürüm mit 7 € Rabatt durch zwei Bosna und kassiert 2,80 € unter derselben Parkreferenz', async () => {
  const { screen, add, total, storage, saveSale, db } = await openDiscountedDuerum()

  // Erste Bosna: 4,90 € liegen unter dem Rabatt von 7,00 €.
  await add('Bosna')
  const lines = screen.findAll('.order-line')
  expect(lines).toHaveLength(1)
  expect(lines[0]!.text()).toContain('Bosna')
  expect(screen.get('#order-heading').text()).toBe('Firma Huber')
  const options = screen.get('.checkout .options')
  expect(options.attributes('disabled')).toBeUndefined()
  expect(options.text()).toContain('Abholung 12:30')
  expect(options.text().replace(/\s/g, '')).toContain('−€7,00')
  await expectNoSaveOrCheckout(screen, storage, saveSale, 'Rabatt über Bestellwert')

  // Der übernommene Rabatt muss ohne erneute Eingabe wirksam werden.
  await add('Bosna')
  expect(screen.get('.checkout-button').attributes('disabled')).toBeUndefined()
  expect(total()).toBe('€2,80')
  expect(screen.get('.checkout .options').text().replace(/\s/g, '')).toContain('−€7,00')
  expect(storage.park).not.toHaveBeenCalled()

  // Barzahlung bis zum Abschluss.
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(storage.park).toHaveBeenCalledTimes(1)
  await screen.get('.quick-button').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  await screen.get('.settle').trigger('click')
  await flushPromises()
  expect(screen.get('[role="status"]').text().replace(/\s/g, '')).toContain('€2,80')

  const bosnaOnly = [{ productId: 'bosna', name: 'Bosna', quantity: 2, unitPriceCents: 490, extras: [] }]
  const saved = storage.park.mock.calls[0]![0]
  expect(saved).toMatchObject({ id: 'park-duerum-7', name: 'Firma Huber', note: 'Abholung 12:30', discountCents: 700, lines: bosnaOnly })
  expect(saved.lines).toHaveLength(1)
  expect(storage.reserve).toHaveBeenCalledTimes(1)
  const reserved = storage.reserve.mock.calls[0]![0]
  expect(saveSale).toHaveBeenCalledTimes(1)
  const sold = saveSale.mock.calls[0]![0]
  for (const request of [reserved, sold]) {
    expect(request).toMatchObject({
      parkedOrderId: 'park-duerum-7', note: 'Abholung 12:30', discountCents: 700,
      lines: bosnaOnly, payments: [{ method: 'cash', amountCents: 280 }],
    })
    expect(request.lines).toHaveLength(1)
    expect(request.payments).toHaveLength(1)
  }
  expect(sold.requestId).toBe(reserved.requestId)
  expect(db.has('park-duerum-7')).toBe(false)
})

it('erlaubt eine Rabattkorrektur nach dem ersten Ersatzartikel', async () => {
  const { screen, add, total, storage } = await openDiscountedDuerum()
  await add('Bosna')
  // Rabattbearbeitung bleibt erreichbar; Rabatt gleich Bestellwert ist nicht übernehmbar.
  await screen.get('.checkout .options').trigger('click')
  expect(screen.get<HTMLInputElement>('#order-options-note').element.value).toBe('Abholung 12:30')
  const apply = () => screen.get('.dialog-actions .primary-button')
  await screen.get('[data-mode="fixed"]').trigger('click')
  await screen.get('#order-options-euro').setValue('4,90')
  expect(apply().attributes('disabled')).toBeDefined()
  expect(screen.get('.dialog-summary [role="alert"]').exists()).toBe(true)
  await apply().trigger('click')
  expect(screen.find('#order-options-euro').exists()).toBe(true)

  // Tatsächliche Korrektur auf 2,00 €: Bestellung wird gültig (2,90 €), ohne sofortigen Schreibvorgang.
  await screen.get('#order-options-euro').setValue('2,00')
  expect(apply().attributes('disabled')).toBeUndefined()
  expect(screen.get('.preview-total').text().replace(/\s/g, '')).toBe('€2,90')
  await apply().trigger('click')
  await flushPromises()
  expect(screen.find('#order-options-euro').exists()).toBe(false)
  expect(total()).toBe('€2,90')
  expect(screen.get('.checkout .options').text().replace(/\s/g, '')).toContain('−€2,00')
  expect(screen.get('.checkout-button').attributes('disabled')).toBeUndefined()
  expect(storage.park).not.toHaveBeenCalled()
  expect(screen.get('.checkout .options').text()).toContain('Abholung 12:30')
  await screen.get('.park').trigger('click')
  await flushPromises()
  expect(screen.get('.park-form button[type="submit"]').attributes('disabled')).toBeUndefined()
  await screen.get('.park-form').trigger('submit')
  await flushPromises()
  expect(storage.park).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
    id: 'park-duerum-7', note: 'Abholung 12:30', discountCents: 200,
  }))
})

it('sperrt Kassieren und Aktualisieren, solange der Rabatt genau den Bestellwert erreicht', async () => {
  const { screen, add, total, storage, saveSale } = await openDiscountedDuerum()
  // Käsekrainer 4,50 € + Ayran 2,50 € = 7,00 € = Rabatt.
  await add('Käsekrainer')
  await add('Ayran')
  expect(screen.findAll('.order-line')).toHaveLength(2)
  expect(screen.get('.checkout .options').attributes('disabled')).toBeUndefined()
  await expectNoSaveOrCheckout(screen, storage, saveSale, 'Rabatt gleich Bestellwert')
  // Erst eine weitere Ayran hebt den Bestellwert über den Rabatt.
  await screen.get('[aria-label="Menge von Ayran erhöhen"]').trigger('click')
  await flushPromises()
  expect(total()).toBe('€2,50')
  expect(screen.get('.checkout-button').attributes('disabled')).toBeUndefined()
  expect(storage.park).not.toHaveBeenCalled()
})

it('erlaubt die Korrektur eines abgewiesenen Stornogrunds und sperrt Änderungen bei unklarer Antwort', async () => {
  const storage = ledger()
  storage.listSales.mockResolvedValue({ sales: [{ ...bosna, ...createSaleResult(bosna, 1), createdAt: '2026-04-04T10:00:00Z' }], hasMore: false })
  storage.reverse.mockRejectedValueOnce('Stornogrund enthält ungültige Zeichen').mockRejectedValue('Verbindung unterbrochen')
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.storno-button').trigger('click')
  const submit = async (reason: string) => {
    await screen.get('#storno-reason').setValue(reason)
    await screen.get('.confirm-storno').trigger('click')
    await flushPromises()
  }
  await submit('Test\u007f')
  expect(screen.get('.confirm-storno').attributes('disabled')).toBeDefined()
  expect(storage.reverse).not.toHaveBeenCalled()
  await submit('Erster Versuch')
  expect(storage.reverse).toHaveBeenCalledTimes(1)
  await submit('Korrigiert')
  expect(storage.reverse).toHaveBeenCalledTimes(3)
  expect(storage.reverse.mock.calls[1]![0]).toBe(storage.reverse.mock.calls[2]![0])
  await submit('Anderer Grund')
  expect(storage.reverse).toHaveBeenCalledTimes(3)
  expect(screen.text()).toContain('ursprünglichen Stornogrund')
})

it('warnt bei überfälliger Sicherung und prüft auf Wunsch erneut', async () => {
  const storage = { ...ledger(), maintainBackup: vi.fn()
    .mockResolvedValueOnce({ failed: true, overdue: true })
    .mockResolvedValueOnce({ failed: false, overdue: false }) }
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await flushPromises()
  expect(screen.get('.backup-warning').text()).toContain('überfällig')
  await screen.get('.backup-warning button').trigger('click')
  await flushPromises()
  expect(screen.find('.backup-warning').exists()).toBe(false)
})

it('zeigt den gebuchten Beleg, druckt nur ein Original und sucht unabhängig vom Warenkorb', async () => {
  const print = vi.spyOn(window, 'print').mockImplementation(() => {})
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 42))
  const sale = {
    ...bosna, ...createSaleResult(bosna, 42), createdAt: '2026-04-04T10:00:00Z',
    business: { name: 'Stand Ost', address: 'Demo 1, Wien', registerId: 'DEMO' },
    isReversal: false, isReversed: false, reversalReason: null, reversedBySaleId: null,
  }
  const storage = {
    ...ledger(), getReceipt: vi.fn(async () => sale),
    searchSales: vi.fn(async () => ({ sales: [sale], hasMore: false })),
  }
  const screen = mount(RegisterScreen, { props: { storage, saveSale }, global: { stubs: { teleport: true } } })
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  await screen.get('.receipt-tools button').trigger('click')
  await flushPromises()
  expect(storage.getReceipt).toHaveBeenCalledWith(42)
  expect(screen.get('.receipt-paper').text()).toContain('Stand Ost')
  expect(screen.find('.receipt-copy').exists()).toBe(false)
  await screen.get('.receipt-print-button').trigger('click')
  expect(print).toHaveBeenCalledTimes(1)
  expect(screen.find('.receipt-copy').exists()).toBe(false)
  await screen.get('.receipt-printed-button').trigger('click')
  expect(screen.get('.receipt-copy').text()).toBe('KOPIE')
  await screen.get('.receipt-icon-button').trigger('click')
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.search-number').setValue('42')
  await screen.get('.history-search').trigger('submit')
  await flushPromises()
  expect(storage.searchSales).toHaveBeenLastCalledWith({ number: '42', date: '' }, undefined)
  await screen.get('.receipt-copy-button').trigger('click')
  await flushPromises()
  expect(screen.get('.receipt-copy').text()).toBe('KOPIE')
  expect(saveSale).toHaveBeenCalledTimes(1)
  print.mockRestore()
})

/** Schichtspeicher für die Kassenoberfläche: getShift liefert den aktuellen Stand. */
function shiftStorage() {
  let open: Shift | null = null
  const shiftOf = (openingCents: number, requestId: string): Shift => ({
    openRequestId: requestId, closeRequestId: null, shiftId: 3, status: 'open', openedAt: '2026-12-19T06:00:00.000Z',
    openingCents, closedAt: null, countedCents: null, expectedCents: null, differenceCents: null,
    openCardRefundCount: 0, openCardRefundCents: 0,
    totals: { tipCents: 0, openingCents, depositCents: 0, withdrawalCents: 0, cashSalesCents: 0, cashRefundCents: 0, expectedCents: openingCents },
    movements: [],
  })
  const operations = {
    getShift: vi.fn(async () => open),
    listShifts: vi.fn(async () => []),
    openShift: vi.fn(async (requestId: string, openingCents: number) => (open = shiftOf(openingCents, requestId))),
    cashMovement: vi.fn(), closeShift: vi.fn(), dailyReport: vi.fn(), exportCsv: vi.fn(),
  } satisfies OperationsStorage
  return { operations, closeElsewhere: () => { open = null } }
}

async function openShiftInDialog(screen: ReturnType<typeof mount>) {
  await screen.get('.opening-input').setValue('100')
  await screen.get('.open-button').trigger('click')
  await flushPromises()
  await screen.get('.ops-actions .secondary-button').trigger('click')
  await flushPromises()
}

it('öffnet ohne offene Schicht statt der Zahlung den Schichtdialog und gibt nach Eröffnung frei', async () => {
  const { operations, closeElsewhere } = shiftStorage()
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 5))
  const storage = { ...ledger(), operations }
  const screen = mount(RegisterScreen, { props: { storage, saveSale }, attachTo: document.body })
  await flushPromises()

  const checkout = screen.get('button.checkout-button')
  expect(checkout.text()).toBe('Schicht eröffnen')
  // Auch ohne Artikel erreichbar, damit die Schicht direkt eröffnet werden kann.
  expect(checkout.attributes('disabled')).toBeUndefined()
  expect(screen.get('.shift-dot').attributes('aria-label')).toBe('geschlossen')

  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  expect(checkout.text()).toBe('Schicht eröffnen')
  await checkout.trigger('click')
  await flushPromises()
  expect(screen.find('.ops-dialog').exists()).toBe(true)
  expect(screen.find('.quick-button').exists()).toBe(false)
  expect(storage.reserve).not.toHaveBeenCalled()

  // Ohne Eröffnung schließen: weiterhin gesperrt, die Bestellung bleibt erhalten.
  await screen.get('.ops-actions .secondary-button').trigger('click')
  await flushPromises()
  expect(screen.find('.ops-dialog').exists()).toBe(false)
  expect(checkout.text()).toBe('Schicht eröffnen')
  expect(screen.get('.order-line').text()).toContain('Bosna')

  await checkout.trigger('click')
  await flushPromises()
  await openShiftInDialog(screen)
  expect(operations.openShift).toHaveBeenCalledExactlyOnceWith(expect.any(String), 10000)
  expect(screen.get('.shift-dot').attributes('aria-label')).toBe('offen')
  expect(checkout.text()).toBe('Kassieren')

  await cash(screen)
  await flushPromises()
  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(screen.get('[role="status"]').text()).toContain('Verkauf Nr. 5')

  // Wird die Schicht anderswo geschlossen, übernimmt die Kasse den Zustand beim nächsten Öffnen.
  closeElsewhere()
  await screen.get('.nav-button.operations').trigger('click')
  await flushPromises()
  await screen.get('.ops-actions .secondary-button').trigger('click')
  await flushPromises()
  expect(screen.get('.shift-dot').attributes('aria-label')).toBe('geschlossen')
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await checkout.trigger('click')
  await flushPromises()
  expect(screen.find('.ops-dialog').exists()).toBe(true)
  expect(screen.find('.quick-button').exists()).toBe(false)
  expect(saveSale).toHaveBeenCalledTimes(1)
})

it('sperrt Storno ohne offene Schicht und gibt es nach Eröffnung frei', async () => {
  const { operations } = shiftStorage()
  const sale = {
    ...bosna, ...createSaleResult(bosna, 1), createdAt: '2026-12-19T10:00:00Z',
    isReversed: false, reversedBySaleId: null, isReversal: false, reversalReason: null,
  }
  const reversal = {
    ...sale, saleId: 2, requestId: 'storno', totalCents: -490, changeCents: -(sale.changeCents ?? 0),
    isReversal: true, reversalReason: 'Falsch erfasst',
  }
  const storage = {
    ...ledger(), operations,
    listSales: vi.fn(async () => ({ sales: [sale], hasMore: false })),
    reverse: vi.fn(async (requestId: string) => ({ ...reversal, requestId })),
  }
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() }, attachTo: document.body })
  await flushPromises()

  await screen.get('.history').trigger('click')
  await flushPromises()
  const storno = screen.get('[data-sale-id="1"] .storno-button')
  expect(storno.attributes('disabled')).toBeDefined()
  expect(screen.get('.dialog-body .notice--warning').text()).toContain('Schicht eröffnen')
  await storno.trigger('click')
  expect(screen.find('#storno-reason').exists()).toBe(false)
  expect(storage.reverse).not.toHaveBeenCalled()
  // Belegkopien bleiben auch ohne Schicht verfügbar.
  expect(screen.get('[data-sale-id="1"] .receipt-copy-button').attributes('disabled')).toBeUndefined()

  await screen.get('.dialog-actions .secondary-button').trigger('click')
  await screen.get('.nav-button.operations').trigger('click')
  await flushPromises()
  await openShiftInDialog(screen)

  await screen.get('.history').trigger('click')
  await flushPromises()
  expect(screen.find('.dialog-body .notice--warning').exists()).toBe(false)
  expect(screen.get('[data-sale-id="1"] .storno-button').attributes('disabled')).toBeUndefined()
  await screen.get('[data-sale-id="1"] .storno-button').trigger('click')
  await screen.get('#storno-reason').setValue('Falsch erfasst')
  await screen.get('.confirm-storno').trigger('click')
  await flushPromises()
  expect(storage.reverse).toHaveBeenCalledExactlyOnceWith(expect.any(String), { saleId: 1, reason: 'Falsch erfasst' })
})

it('markiert nur den Küchenbon aus dem Verlauf als Nachdruck, nicht den ersten nach dem Verkauf', async () => {
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 42))
  const sale = {
    ...bosna, ...createSaleResult(bosna, 42), createdAt: '2026-04-04T10:00:00Z',
    business: { name: 'Stand Ost', address: 'Demo 1, Wien', registerId: 'DEMO' },
    isReversal: false, isReversed: false, reversalReason: null, reversedBySaleId: null,
  }
  const storage = {
    ...ledger(), getReceipt: vi.fn(async () => sale),
    listSales: vi.fn(async () => ({ sales: [sale], hasMore: false })),
    searchSales: vi.fn(async () => ({ sales: [sale], hasMore: false })),
  }
  const screen = mount(RegisterScreen, { props: { storage, saveSale }, global: { stubs: { teleport: true } } })
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()

  const kitchen = screen.findAll('.receipt-tools button').find(button => button.text().includes('Küchenbon'))!
  await kitchen.trigger('click')
  await flushPromises()
  expect(screen.get('.receipt-paper').attributes('data-mode')).toBe('kitchen')
  expect(screen.find('.receipt-kitchen-reprint').exists()).toBe(false)
  expect(screen.get('#receipt-dialog-title').text()).toBe('Küchenbon Nr. 42')
  await screen.get('.receipt-icon-button').trigger('click')

  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('[data-sale-id="42"] .receipt-kitchen-button').trigger('click')
  await flushPromises()
  expect(storage.getReceipt).toHaveBeenLastCalledWith(42)
  expect(screen.get('.receipt-paper').attributes('data-mode')).toBe('kitchen-copy')
  expect(screen.get('#receipt-dialog-title').text()).toBe('Küchenbon Nr. 42 – Nachdruck')
  expect(screen.findAll('.receipt-kitchen-reprint')).toHaveLength(2)
  await screen.get('.receipt-icon-button').trigger('click')

  // Referenz aus Bericht und CSV wird auf die bestehende Nummernsuche abgebildet.
  await screen.get('.search-number').setValue('V-42')
  await screen.get('.history-search').trigger('submit')
  await flushPromises()
  expect(storage.searchSales).toHaveBeenLastCalledWith({ number: '42', date: '' }, undefined)
  expect(saveSale).toHaveBeenCalledTimes(1)
})

/** Fiskalstatus-Attrappe: production ohne Ausfall, umschaltbar durch das simulierte Backend. */
function fiscalStorage() {
  const status: FiscalStatus = {
    mode: 'production', business: { name: 'Stand', address: 'Wien', taxNumber: '12-345/6789' }, registerId: 'IMBISS-01',
    signerOptions: [], signer: null, cardPin: { configured: false, sessionOnly: false }, aesChecksum: 'x', startReceipt: null,
    registration: null, startVerification: null, outage: null, due: { monthly: null, annual: null },
    annualVerificationPending: null, lastReceipt: null, lastDepExportAt: null,
  }
  let next: Promise<FiscalStatus> | null = null
  const fiscal = {
    status: vi.fn(async () => next ? next : structuredClone(status)),
  } as unknown as FiscalStorage
  return {
    fiscal,
    status,
    fail(error: Error) { next = Promise.reject(error); next.catch(() => {}) },
    defer() {
      let resolve!: () => void
      next = new Promise(done => { resolve = () => { next = null; done(structuredClone(status)) } })
      return resolve
    },
  }
}

async function fiscalScreen(memory: ReturnType<typeof fiscalStorage>, onSave: () => void = () => {}) {
  const { operations } = shiftStorage()
  await operations.openShift('shift-1', 10000)
  const saveSale = vi.fn(async (request: SaleRequest) => {
    onSave()
    return createSaleResult(request, 7)
  })
  const storage = { ...ledger(), operations: { ...operations, fiscal: memory.fiscal } }
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout: async () => null }, attachTo: document.body })
  await flushPromises()
  return { screen, saveSale }
}

it('zeigt einen beim Verkauf erkannten Signaturausfall sofort nach saveSale', async () => {
  const memory = fiscalStorage()
  // Das Backend erkennt beim Signieren dieses Verkaufs den Ausfall.
  const { screen, saveSale } = await fiscalScreen(memory, () => {
    memory.status.outage = { since: '2026-12-19T11:00:00.000Z', reason: 'Signaturkarte antwortet nicht', unsignedReceipts: 1, detected: true }
  })
  expect(screen.get('.mode-badge').text()).toBe('RKSV aktiv')
  expect(screen.find('.fiscal-alert').exists()).toBe(false)
  const calls = vi.mocked(memory.fiscal.status).mock.calls.length

  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()

  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(vi.mocked(memory.fiscal.status).mock.calls.length).toBeGreaterThan(calls)
  expect(screen.get('.mode-badge').text()).toBe('Signaturausfall')
  const alert = screen.get('.fiscal-alert')
  expect(alert.attributes('role')).toBe('alert')
  expect(alert.text()).toContain('Sicherheitseinrichtung ausgefallen')
  expect(alert.text()).toContain('Ersatzkasse')
  expect(alert.text()).toContain('FinanzOnline')
  expect(alert.text()).toContain('wiederherstellen')
  const notice = screen.get('.sale-notice')
  expect(notice.classes()).toContain('notice--warning')
  expect(notice.classes()).not.toContain('notice--success')
  expect(notice.text()).toContain('Beleg ohne Signatur')

  await screen.get('.fiscal-alert-open').trigger('click')
  await flushPromises()
  expect(screen.find('.ops-tab--fiscal[aria-selected="true"]').exists()).toBe(true)
})

/** Produktivkasse mit A-Trust-Karte nach einem Neustart: PIN nur sitzungsweise speicherbar und daher weg. */
function restartedWithoutPin() {
  const memory = fiscalStorage()
  memory.status.signerOptions = [{ id: 'atrust', label: 'A-Trust a.sign RK CHIP', offline: true }]
  memory.status.signer = { optionId: 'atrust', state: 'ok', certificateSerial: '3d1c9a7f', issuer: 'A-Trust', validUntil: '2029-01-01T00:00:00.000Z', checkedAt: '2026-12-01T08:00:00.000Z', message: null }
  memory.status.cardPin = { configured: false, sessionOnly: true }
  memory.fiscal.saveCardPin = vi.fn(async () => {
    memory.status.cardPin = { configured: true, sessionOnly: true }
    return memory.status.cardPin
  })
  return memory
}

it('sperrt nach einem Neustart ohne Karten-PIN das Kassieren und führt zur PIN-Eingabe', async () => {
  const memory = restartedWithoutPin()
  const { screen, saveSale } = await fiscalScreen(memory)
  expect(screen.get('.mode-badge').text()).toBe('Karten-PIN fehlt')
  expect(screen.get('.mode-badge').classes()).toContain('failure')
  const alert = screen.get('.pin-alert')
  expect(alert.attributes('role')).toBe('alert')
  expect(alert.text()).toContain('Karten-PIN fehlt')
  expect(alert.text()).toContain('Bestellungen bleiben erhalten')

  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(screen.find('#payment-dialog-title').exists()).toBe(false)
  expect(screen.find('.ops-tab--fiscal[aria-selected="true"]').exists()).toBe(true)
  expect(screen.get('.fiscal-badge').text()).toBe('Karten-PIN fehlt')

  await screen.get('.card-pin-input').setValue('0042')
  await screen.get('.card-pin').trigger('submit')
  await flushPromises()
  expect(memory.fiscal.saveCardPin).toHaveBeenCalledExactlyOnceWith('0042')
  expect(screen.get('.fiscal-badge').text()).toBe('Produktivbetrieb')
  expect(screen.get('.mode-badge').text()).toBe('RKSV aktiv')
  expect((screen.get('.card-pin-input').element as HTMLInputElement).value).toBe('')

  await screen.get('[aria-label="Dialog schließen"]').trigger('click')
  await flushPromises()
  expect(screen.find('.pin-alert').exists()).toBe(false)
  // Die Bestellung ist erhalten und wird jetzt regulär kassiert.
  await cash(screen)
  await flushPromises()
  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(memory.fiscal.saveCardPin).toHaveBeenCalledOnce()
})

it('öffnet die PIN-Eingabe direkt aus dem Hinweis, ohne bei Statusabfragen zu prüfen', async () => {
  const memory = restartedWithoutPin()
  const { screen } = await fiscalScreen(memory)
  await screen.get('.open-card-pin').trigger('click')
  await flushPromises()
  expect(screen.find('.ops-tab--fiscal[aria-selected="true"]').exists()).toBe(true)
  expect(screen.find('.card-pin-input').exists()).toBe(true)
  await screen.get('.reload-status').trigger('click')
  await flushPromises()
  expect(vi.mocked(memory.fiscal.status).mock.calls.length).toBeGreaterThan(2)
  expect(memory.fiscal.saveCardPin).not.toHaveBeenCalled()
})

it('setzt eine offene Zahlung auch ohne Karten-PIN mit derselben Vorgangs-ID fort', async () => {
  const memory = restartedWithoutPin()
  const { operations } = shiftStorage()
  await operations.openShift('shift-1', 10000)
  const saveSale = vi.fn().mockResolvedValue(createSaleResult(bosna, 1))
  const recoverCheckout = vi.fn().mockResolvedValue({ request: bosna, result: null })
  const storage = { ...ledger(), operations: { ...operations, fiscal: memory.fiscal } }
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout }, attachTo: document.body })
  await flushPromises()
  expect(screen.get('.mode-badge').text()).toBe('Karten-PIN fehlt')
  expect(screen.get('.checkout-button').text()).toBe('Verkauf fortsetzen')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(saveSale).toHaveBeenCalledExactlyOnceWith(bosna, null)
  expect(memory.fiscal.saveCardPin).not.toHaveBeenCalled()
})

it('lässt den erfassten Signaturausfall auch ohne Karten-PIN unverändert kassieren', async () => {
  const memory = restartedWithoutPin()
  memory.status.outage = { since: '2026-12-19T09:00:00.000Z', reason: 'Karte defekt', unsignedReceipts: 1, detected: false }
  const { screen, saveSale } = await fiscalScreen(memory)
  expect(screen.get('.mode-badge').text()).toBe('Signaturausfall')
  expect(screen.find('.pin-alert').exists()).toBe(false)
  expect(screen.find('.fiscal-alert').exists()).toBe(true)
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(saveSale).toHaveBeenCalledTimes(1)
})

it('zeigt keinen grünen Hinweis, solange der Fiskalstatus nach dem Verkauf aussteht', async () => {
  const memory = fiscalStorage()
  let release: (() => void) | undefined
  const { screen } = await fiscalScreen(memory, () => { release = memory.defer() })
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(screen.get('.sale-notice').classes()).toContain('notice--info')
  expect(screen.get('.sale-notice').text()).toContain('RKSV-Status wird geprüft')
  release!()
  await flushPromises()
  expect(screen.get('.sale-notice').classes()).toContain('notice--success')
  expect(screen.get('.mode-badge').text()).toBe('RKSV aktiv')
})

it('warnt nach dem Verkauf, wenn die Statusabfrage fehlschlägt', async () => {
  const memory = fiscalStorage()
  const { screen } = await fiscalScreen(memory, () => memory.fail(new Error('Speicher gesperrt')))
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(screen.get('.sale-notice').classes()).toContain('notice--warning')
  expect(screen.get('.sale-notice').text()).toContain('RKSV-Status nicht bestätigt')
  expect(screen.get('.mode-badge').text()).toBe('RKSV unklar')
})

it('hält bei widersprüchlicher Bestätigung ohne Journal Bestellung und Buchungs-ID fest', async () => {
  const saveSale = vi.fn<(request: SaleRequest) => Promise<SaleResult>>()
    .mockImplementationOnce(async request => ({ ...createSaleResult(request, 8), totalCents: 1 }))
    .mockImplementationOnce(async request => ({ ...createSaleResult(request, 8), requestId: 'fremd' }))
    .mockImplementationOnce(async request => ({ ...createSaleResult(request, 8), saleId: 0 }))
    .mockImplementation(async request => createSaleResult(request, 8))
  const storage = ledger()
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  const [request] = saveSale.mock.calls[0]!
  for (let attempt = 0; attempt < 2; attempt++) {
    expect(screen.find('[role="status"]').exists()).toBe(false)
    expect(screen.get('[role="alert"]').text()).toContain('Bestätigung passt nicht zur Zahlung')
    expect(screen.get('.order-line').text()).toContain('Bosna')
    expect(screen.get('.checkout-button').text()).toBe('Verkauf fortsetzen')
    expect(screen.get('.product-button').attributes('disabled')).toBeDefined()
    expect(screen.get('.recovery-help').text()).toContain('ohne neue Belastung')
    await screen.get('.checkout-button').trigger('click')
    await flushPromises()
  }
  expect(screen.get('[role="alert"]').text()).toContain('Bestätigung passt nicht zur Zahlung')
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(saveSale).toHaveBeenCalledTimes(4)
  expect(saveSale.mock.calls.every(([sent]) => sent === request)).toBe(true)
  expect(storage.reserve).toHaveBeenCalledTimes(1)
  expect(screen.get('[role="status"]').text()).toContain('Nr. 8')
  expect(screen.find('.order-line').exists()).toBe(false)
})

it('zeigt bei verlorener Zahlungsantwort die erhaltene Bestellung und gleicht ohne neue Buchung ab', async () => {
  const sale = {
    ...bosna, ...createSaleResult(bosna, 21), createdAt: '2026-12-19T11:30:00Z',
    business: { name: 'Stand Ost', address: 'Demo 1, Wien', registerId: 'DEMO' },
    isReversal: false, isReversed: false, reversalReason: null, reversedBySaleId: null,
  }
  const storage = { ...ledger(), getReceipt: vi.fn(async () => sale) }
  const saveSale = vi.fn().mockRejectedValue(new Error('Keine Antwort vom lokalen Speicher.'))
  const recoverCheckout = vi.fn().mockResolvedValueOnce(null)
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout }, global: { stubs: { teleport: true } } })
  await flushPromises()
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  const [request] = saveSale.mock.calls[0]!
  const dialog = screen.get('[role="alertdialog"]')
  expect(dialog.text()).toContain('Buchungsstatus ungeklärt')
  expect(dialog.get('.held-order').text()).toContain('1 × Bosna')
  expect(dialog.get('.held-total').text().replace(/\s/g, '')).toBe('€4,90')
  expect(dialog.get('.held-order').text()).toContain('Bar')
  expect(dialog.get('.held-steps').text()).toContain('Nicht erneut kassieren')
  expect(screen.find('[role="status"]').exists()).toBe(false)

  // Antwort kommt nach Neustart als bestätigte Buchung derselben Anfrage.
  recoverCheckout.mockResolvedValue({ request, result: createSaleResult(request, 21) })
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(screen.get('[role="status"]').text()).toContain('Nr. 21')
  expect(screen.get('.recovery-help').text()).toContain('bereits gebucht')
  expect(screen.get('.receipt-tools button').text()).toContain('Kopie')
  expect(screen.get('.checkout-button').text()).toBe('Neue Bestellung')

  // Aus der Druckansicht heraus wird weder gebucht noch der Zustand gewechselt.
  await screen.get('.receipt-tools button').trigger('click')
  await flushPromises()
  expect(screen.find('.receipt-paper').exists()).toBe(true)
  await screen.get('.checkout-button').trigger('click')
  expect(screen.get('.checkout-button').text()).toBe('Neue Bestellung')
  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(storage.reserve).toHaveBeenCalledTimes(1)
})

it('bindet eine bereits gesendete Zahlung auch bei erneuter fremder Bestätigung', async () => {
  const foreign = { request: bosna, result: createSaleResult(bosna, 12) }
  const recoverCheckout = vi.fn().mockResolvedValueOnce(null).mockResolvedValue(foreign)
  const saveSale = vi.fn().mockResolvedValueOnce(foreign.result).mockRejectedValueOnce(new Error('Speicher voll'))
    .mockImplementation((request: SaleRequest) => Promise.resolve(createSaleResult(request, 13)))
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale, recoverCheckout } })
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  await flushPromises()
  await screen.get('.retry').trigger('click')
  await flushPromises()
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Speicher voll')
  expect(screen.get('.held-order').text()).toContain('Käsekrainer')
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.checkout-button').text()).toBe('Verkauf fortsetzen')
  expect(screen.find('[role="status"]').exists()).toBe(false)
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  const ids = saveSale.mock.calls.map(([sent]) => sent.requestId)
  expect(new Set(ids).size).toBe(1)
  expect(screen.get('[role="status"]').text()).toContain('Nr. 13')
})

it('zeigt nach Neustart mit offener Buchung eine passende Bedienhilfe', async () => {
  const recoverCheckout = vi.fn().mockResolvedValue({ request: bosna, result: null })
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale: vi.fn(), recoverCheckout } })
  await flushPromises()
  expect(screen.get('.recovery-help').text()).toContain('Verkauf fortsetzen')
  expect(screen.get('[role="alert"]').text()).toContain('Bar €')
})

it('nennt nach Neustart einer bestätigten Kartenzahlung keine erneute Belastung', async () => {
  const request = createSaleRequest(bosna, 'karte', [{ method: 'card', amountCents: 490, tenderedCents: 490, confirmed: true }])
  const recoverCheckout = async () => ({ request, result: null, reserved: true, cardConfirmed: true })
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale: vi.fn(), recoverCheckout } })
  await flushPromises()
  expect(screen.get('.recovered-card').text()).toContain('nicht erneut belasten')
  const open = mount(RegisterScreen, {
    props: { storage: ledger(), saveSale: vi.fn(), recoverCheckout: async () => ({ request, result: null, reserved: true }) },
  })
  await flushPromises()
  expect(open.get('.recovered-card').text()).toContain('letzte Transaktion prüfen')
})

it('verwirft Tastaturauslösungen während eines Dialogwechsels und bei gehaltener Taste', async () => {
  const storage = ledger()
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() }, attachTo: document.body })
  await screen.get('.product-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await screen.get('.quick-button').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  const key = (init: KeyboardEventInit, type = 'keydown') => {
    const event = new KeyboardEvent(type, { cancelable: true, bubbles: true, ...init })
    screen.get('.settle').element.dispatchEvent(event)
    return event.defaultPrevented
  }
  expect(key({ key: 'Enter' })).toBe(true)
  expect(key({ key: ' ' }, 'keyup')).toBe(true)
  await new Promise(resolve => setTimeout(resolve, 500))
  expect(key({ key: 'Enter' })).toBe(false)
  expect(key({ key: 'Enter', repeat: true })).toBe(true)
  expect(key({ key: 'Escape' })).toBe(false)
})

it('verwirft geänderte Parkbestellungen erst nach zweitem Tippen auf Leeren', async () => {
  const storage = ledger()
  storage.park.mockImplementation(async (order: ParkedOrder) => order)
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  storage.listParked.mockResolvedValue([])
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('#parked-order-name').setValue('Tisch 4')
  await screen.get('.park-form').trigger('submit')
  await flushPromises()
  const saved = storage.park.mock.calls[0]![0]
  storage.listParked.mockResolvedValue([saved])
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  await flushPromises()
  await screen.get('[aria-label^="Ayran hinzufügen"]').trigger('click')
  await screen.get('.clear-button').trigger('click')
  expect(screen.get('.clear-warning').text()).toContain('„Tisch 4“')
  expect(screen.get('.clear-button').text()).toContain('Verwerfen')
  expect(screen.findAll('.order-line')).toHaveLength(2)
  await screen.get('.clear-button').trigger('click')
  expect(screen.find('.order-line').exists()).toBe(false)
  expect(screen.find('.clear-warning').exists()).toBe(false)
})

it('meldet der Datensicherung nur ungeparkte oder ungespeicherte Bestellungen', async () => {
  const { operations } = shiftStorage()
  const recovery = { exportProtected: vi.fn(), inspectProtected: vi.fn(), restoreProtected: vi.fn() }
  const storage = { ...ledger(), operations: { ...operations, recovery } }
  storage.park.mockImplementation(async (order: ParkedOrder) => order)
  storage.listParked.mockResolvedValue([])
  const screen = mount(RegisterScreen, { props: { storage, saveSale: vi.fn() } })
  await flushPromises()
  const backupWarning = async () => {
    await screen.get('.nav-button.operations').trigger('click')
    await flushPromises()
    await screen.get('#ops-tab-backup').trigger('click')
    await flushPromises()
    const warning = screen.find('.draft-warning')
    const text = warning.exists() ? warning.text().replace(/\s+/g, ' ') : null
    await screen.get('.ops-actions .secondary-button').trigger('click')
    await flushPromises()
    return text
  }
  expect(await backupWarning()).toBeNull()
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  expect(await backupWarning()).toContain('1 Artikel')
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('#parked-order-name').setValue('Tisch 4')
  await screen.get('.park-form').trigger('submit')
  await flushPromises()
  const saved = storage.park.mock.calls[0]![0]
  storage.listParked.mockResolvedValue([saved])
  await screen.get('.park').trigger('click')
  await flushPromises()
  await screen.get('.resume-button').trigger('click')
  await flushPromises()
  // Unverändert gespeichert: keine irreführende Warnung.
  expect(await backupWarning()).toBeNull()
  await screen.get('[aria-label^="Ayran hinzufügen"]').trigger('click')
  const warning = await backupWarning()
  expect(warning).toContain('„Tisch 4“')
  expect(warning).toContain('„Aktualisieren“ speichern')
  await screen.get('.checkout .options').trigger('click')
  await screen.get('[data-mode="fixed"]').trigger('click')
  await screen.get('#order-options-euro').setValue('5,00')
  await screen.get('.dialog-actions .primary-button').trigger('click')
  await screen.get('.remove-button').trigger('click')
  const blocked = await backupWarning()
  expect(blocked).toContain('Rabatt verringern')
  expect(blocked).not.toContain('€')
  await screen.get('.remove-button').trigger('click')
  expect(await backupWarning()).toContain('Ersatzartikel wählen')
})

it('hält „Erneut prüfen“ und „Neue Bestellung“ außerhalb der scrollbaren Hinweise', async () => {
  const full = 'Der Speicher ist voll: Der Kontrollstand der Kasse konnte nicht gespeichert werden. Bereits bestätigte Verkäufe bleiben gültig. Bitte Speicherplatz freigeben und den Buchungsstatus erneut prüfen, bevor weiter kassiert wird.'
  const saveSale = vi.fn().mockRejectedValue(full)
  const recoverCheckout = vi.fn().mockResolvedValueOnce(null)
  const screen = mount(RegisterScreen, { props: { storage: ledger(), saveSale, recoverCheckout } })
  await flushPromises()
  for (const button of screen.findAll('.product-button').slice(0, 10)) await button.trigger('click')
  expect(screen.findAll('.order-line')).toHaveLength(10)
  await cash(screen)
  await flushPromises()
  const card = screen.get('.blocked-card')
  expect(card.get('.blocked-body').text()).toContain('Der Speicher ist voll')
  expect(card.findAll('.held-order dd')[0]!.text().split(' · ')).toHaveLength(10)
  expect(card.find('.blocked-body .retry').exists()).toBe(false)
  expect(card.element.lastElementChild?.classList.contains('retry')).toBe(true)

  const [request] = saveSale.mock.calls[0]!
  recoverCheckout.mockResolvedValue({ request, result: createSaleResult(request, 31) })
  await card.get('.retry').trigger('click')
  await flushPromises()
  const messages = screen.get('.checkout-messages')
  expect(messages.find('.recovery-help').exists()).toBe(true)
  expect(messages.find('.sale-notice').text()).toContain('Nr. 31')
  expect(messages.find('.checkout-button').exists()).toBe(false)
  expect(screen.get('.checkout > .checkout-actions > .checkout-button').text()).toBe('Neue Bestellung')
  expect(saveSale).toHaveBeenCalledTimes(1)
})

function terminal(verified = false) {
  const memory = fiscalStorage()
  memory.status.mode = 'setup'
  const journal = ledger()
  let catalog = createDefaultCatalog()
  const products = {
    getCatalog: vi.fn(async () => catalog),
    saveCatalog: vi.fn(async (next: Catalog) => (catalog = { ...next, revision: next.revision + 1 })),
  }
  const values = new Map<string, string>()
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => values.set(key, value),
  })
  const devices = {
    getDeviceTested: vi.fn(async () => verified),
    setDeviceTested: vi.fn(async (_config: DeviceConfig, tested: boolean) => { verified = tested }),
    getDeviceConfig: vi.fn(async () => ({ printer: 'Testdrucker', drawerEnabled: true })),
    saveDeviceConfig: vi.fn(), listPrinters: vi.fn(async () => ['Testdrucker']),
    testPrinter: vi.fn(), openDrawer: vi.fn(),
  }
  const operations = {
    fiscal: memory.fiscal,
    business: vi.fn(async () => ({ name: 'Teststand', address: 'Wien', registerId: 'DEMO' })),
    saveBusiness: vi.fn(), getShift: vi.fn(), listShifts: vi.fn(async () => []),
    cashMovement: vi.fn(), openShift: vi.fn(), closeShift: vi.fn(), dailyReport: vi.fn(), exportCsv: vi.fn(),
  } satisfies OperationsStorage
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 1))
  const recoverCheckout = vi.fn().mockResolvedValue(null)
  const start = () => mount(RegisterScreen, {
    props: { storage: { ...journal, ...products, devices, operations }, saveSale, recoverCheckout },
  })
  return { devices, operations, start, saveSale, recoverCheckout, values, journal, products, memory }
}

afterEach(() => vi.unstubAllGlobals())

it('führt vom ersten Start zum geladenen Belegkopf und merkt den Fortschritt im Profil', async () => {
  const { start, operations } = terminal()
  const first = start()
  await flushPromises()
  await first.get('.sg-go').trigger('click')
  await flushPromises()
  expect((first.get('.profile input').element as HTMLInputElement).value).toBe('Teststand')
  await first.get('.profile').trigger('submit')
  await flushPromises()
  expect(operations.saveBusiness).toHaveBeenCalledOnce()
  await first.get('.ops-head button').trigger('click')
  expect(first.get('[aria-current=step]').attributes('data-step')).toBe('catalog')
  first.unmount()
  const next = start()
  await flushPromises()
  expect(next.find('.setup-guide').exists()).toBe(false)
  await next.get('.nav-button.operations').trigger('click')
  await flushPromises()
  await next.get('.open-guide').trigger('click')
  expect(next.get('.sg-progress-text').text()).toContain('1 von 5')
  await next.get('.sg-go').trigger('click')
  expect(next.text()).toContain('Sortiment & Kassentasten')
})

it('erlaubt nach bestätigtem Gerätetest einen bewussten Ladenimpuls pro neuer Barbuchung', async () => {
  const { devices, start, operations, saveSale, recoverCheckout, values } = terminal()
  const first = start()
  await flushPromises()
  await first.get('[data-step=devices]').trigger('click')
  await first.get('.sg-go').trigger('click')
  await flushPromises()
  await first.get('.dv-test-print').trigger('click')
  await flushPromises()
  await first.get('.dv-print-yes').trigger('click')
  await first.get('.dv-test-drawer').trigger('click')
  await flushPromises()
  await first.get('.dv-drawer-yes').trigger('click')
  await flushPromises()
  expect(devices.setDeviceTested).toHaveBeenCalledWith({ printer: 'Testdrucker', drawerEnabled: true }, true)
  await first.get('.devices-layer header button').trigger('click')
  expect(first.get('[data-step=devices]').text()).toContain('Erledigt')
  first.unmount()
  expect(devices.openDrawer).toHaveBeenCalledExactlyOnceWith(true)
  expect(saveSale).not.toHaveBeenCalled()
  values.clear() // gelöschter WebView-Cache
  operations.getShift.mockResolvedValue({ shiftId: 1 })
  const screen = start()
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(devices.openDrawer).toHaveBeenCalledOnce()
  devices.openDrawer.mockRejectedValueOnce('Papiermangel')
  const open = screen.get('.open-drawer')
  await Promise.all([open.trigger('click'), open.trigger('click')])
  await flushPromises()
  expect(screen.text()).toContain('Papiermangel')
  expect(screen.find('.open-drawer').exists()).toBe(false)
  expect(saveSale).toHaveBeenCalledOnce()
  expect(devices.openDrawer).toHaveBeenCalledTimes(2)
  screen.unmount()
  recoverCheckout.mockResolvedValue({ request: bosna, result: createSaleResult(bosna, 1) })
  const restarted = start()
  await flushPromises()
  expect(restarted.find('.open-drawer').exists()).toBe(false)
  expect(devices.openDrawer).toHaveBeenCalledTimes(2)
})

it('zeigt eine reservierte Zahlung vor der Ersteinrichtung', async () => {
  const { start, recoverCheckout } = terminal()
  recoverCheckout.mockResolvedValue({ request: bosna, reserved: true })
  const screen = start()
  await flushPromises()
  expect(screen.find('.setup-guide').exists()).toBe(false)
  expect(screen.find('.settlement').exists()).toBe(true)
})

it.each(['card', 'split'])('öffnet die Lade nach %s nur bei gebuchtem Baranteil', async method => {
  const { start, operations, devices, saveSale } = terminal(true)
  operations.getShift.mockResolvedValue({ shiftId: 1 })
  const screen = start()
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  await screen.get(`[data-mode="${method}"]`).trigger('click')
  if (method === 'split') {
    await screen.get('#payment-card-amount').setValue('1,50')
    await screen.get('#payment-cash-given').setValue('3')
  }
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  await screen.get('#payment-card-confirmed').setValue(true)
  await flushPromises()
  expect(screen.find('.open-drawer').exists()).toBe(false)
  await screen.get('.settle').trigger('click')
  await flushPromises()
  expect(devices.openDrawer).not.toHaveBeenCalled()
  expect(screen.find('.open-drawer').exists()).toBe(method === 'split')
  if (method === 'split') {
    await screen.get('.open-drawer').trigger('click')
    await flushPromises()
    expect(devices.openDrawer).toHaveBeenCalledOnce()
  }
  expect(saveSale).toHaveBeenCalledOnce()
})

it('erlaubt nach einem Storno mit Baranteil genau einen Impuls ohne erneute Buchung', async () => {
  const { start, operations, devices, journal, saveSale } = terminal(true)
  operations.getShift.mockResolvedValue({ shiftId: 1 })
  const sale = {
    ...bosna, ...createSaleResult(bosna, 1), createdAt: '2026-12-19T10:00:00Z',
    isReversed: false, reversedBySaleId: null, isReversal: false, reversalReason: null,
  }
  journal.listSales.mockResolvedValue({ sales: [sale], hasMore: false })
  journal.reverse.mockImplementation(async requestId => ({ requestId, saleId: 2, totalCents: -490, changeCents: 0 }))
  const screen = start()
  await flushPromises()
  await screen.get('.history').trigger('click')
  await flushPromises()
  await screen.get('.storno-button').trigger('click')
  await screen.get('#storno-reason').setValue('Falsch erfasst')
  await screen.get('.confirm-storno').trigger('click')
  await flushPromises()
  expect(devices.openDrawer).not.toHaveBeenCalled()
  await screen.get('.open-drawer').trigger('click')
  await flushPromises()
  expect(screen.find('.open-drawer').exists()).toBe(false)
  expect(devices.openDrawer).toHaveBeenCalledOnce()
  expect(journal.reverse).toHaveBeenCalledOnce()
  expect(saveSale).not.toHaveBeenCalled()
})

it('gibt die Kasse bei hängender Lade frei und behält die Sperre beim erneuten Öffnen der Geräte', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
  try {
    const { start, operations, devices, saveSale } = terminal(true)
    operations.getShift.mockResolvedValue(await shiftStorage().operations.openShift('test', 10000))
    devices.openDrawer.mockReturnValue(new Promise(() => {}))
    const screen = start()
    await flushPromises()
    await screen.get('.product-button').trigger('click')
    await cash(screen)
    await flushPromises()
    await screen.get('.open-drawer').trigger('click')
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.drawer)
    expect(screen.text()).toContain('Lade beaufsichtigen')
    expect(screen.get('.operations').attributes('disabled')).toBeUndefined()
    expect(screen.find('.open-drawer').exists()).toBe(false)
    for (let i = 0; i < 2; i++) {
      await screen.get('.operations').trigger('click')
      await flushPromises()
      await screen.get('.open-devices').trigger('click')
      await flushPromises()
      expect(screen.get('.dv-test-print').attributes('disabled')).toBeDefined()
      if (i === 0) {
        window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
        await flushPromises()
        expect(screen.get('.devices-layer header [role=alert]').text()).toContain('nicht abgeschlossen')
        await screen.get('.devices-layer header button').trigger('click')
        expect(screen.find('.devices-layer').exists()).toBe(false)
      }
    }
    await screen.get('.dv-queue-ok').trigger('click')
    expect(screen.get('.dv-test-print').attributes('disabled')).toBeUndefined()
    await vi.advanceTimersByTimeAsync(60000)
    expect(devices.openDrawer).toHaveBeenCalledOnce()
    expect(saveSale).toHaveBeenCalledOnce()
  } finally { vi.useRealTimers() }
})

it('verhindert Übungsbuchungen bei produktiver Kasse ohne lokalen Fortschritt', async () => {
  const { start, memory } = terminal()
  memory.status.mode = 'production'
  const screen = start()
  await flushPromises()
  await screen.get('.operations').trigger('click')
  await flushPromises()
  await screen.get('.open-guide').trigger('click')
  await flushPromises()
  await screen.get('[data-step=shift]').trigger('click')
  expect(screen.get('.sg-note--live').text()).toContain('echter Umsatz')
  expect(screen.find('.sg-go').exists()).toBe(false)
})

it('merkt gespeichertes Sortiment und eine abgeschlossene Demoschicht mit Barverkauf', async () => {
  const { start, operations, products } = terminal()
  const screen = start()
  await flushPromises()
  await screen.get('[data-step=catalog]').trigger('click')
  await screen.get('.sg-go').trigger('click')
  await screen.get('#cm-name').setValue('Käsekrainer vom Grill')
  await screen.get('.save-button').trigger('click')
  await flushPromises()
  expect(products.saveCatalog).toHaveBeenCalledOnce()
  expect(screen.get('[data-step=catalog]').text()).toContain('Erledigt')
  const opened = await shiftStorage().operations.openShift('test', 10000)
  opened.totals.cashSalesCents = 450
  opened.totals.expectedCents = 10450
  operations.getShift.mockResolvedValue(opened)
  operations.closeShift.mockResolvedValue({ ...opened, status: 'closed', countedCents: 10450,
    expectedCents: 10450, differenceCents: 0, closedAt: '2026-12-19T14:00:00Z' })
  await screen.get('[data-step=shift]').trigger('click')
  await screen.get('.sg-go').trigger('click')
  await flushPromises()
  await screen.get('.start-close').trigger('click')
  await screen.get('.counted-input').setValue('104,50')
  await screen.get('.confirm-check input').setValue(true)
  await screen.get('.close-form').trigger('submit')
  await flushPromises()
  expect(operations.closeShift).toHaveBeenCalledOnce()
  await screen.get('.open-guide').trigger('click')
  await flushPromises()
  expect(screen.get('[data-step=shift]').text()).toContain('Erledigt')
  expect(screen.get('.sg-progress-text').text()).toContain('2 von 5')
})

it('übernimmt bei gelöschtem Geräteprüfstand keine alte Freigabe aus dem WebView-Profil', async () => {
  const { start, values, operations, devices } = terminal(false)
  values.set('imbuss.setup.v1', JSON.stringify({ seen: true, devices: JSON.stringify(['Testdrucker', true]) }))
  operations.getShift.mockResolvedValue({ shiftId: 1 })
  const screen = start()
  await flushPromises()
  await screen.get('.product-button').trigger('click')
  await cash(screen)
  await flushPromises()
  expect(screen.find('.open-drawer').exists()).toBe(false)
  expect(screen.text()).toContain('Testbon und Lade bestätigen')
  expect(devices.openDrawer).not.toHaveBeenCalled()
})

it('widerruft den gespeicherten Test bei fehlendem Drucker auch im Einrichtungsfortschritt', async () => {
  const { start, devices } = terminal(true)
  const screen = start()
  await flushPromises()
  expect(screen.get('[data-step=devices]').text()).toContain('Erledigt')
  devices.listPrinters.mockResolvedValue([])
  await screen.get('[data-step=devices]').trigger('click')
  await screen.get('.sg-go').trigger('click')
  await flushPromises()
  expect(devices.setDeviceTested).toHaveBeenCalledWith({ printer: 'Testdrucker', drawerEnabled: true }, false)
  expect(screen.get('.dv-test-print').attributes('disabled')).toBeDefined()
  await screen.get('.devices-layer header button').trigger('click')
  await screen.get('.devices-layer header button').trigger('click')
  expect(screen.get('[data-step=devices]').text()).not.toContain('Erledigt')
})

/** Geparkte Bosna (4,90 €) und eine fremde Parkbestellung im Speicher. */
function parkedBosnaStorage() {
  const bosnaOrder: ParkedOrder = { id: 'park-bosna', name: 'Bosna Theke', lines: bosna.lines, note: '', discountCents: 0 }
  const ayran: ParkedOrder = {
    id: 'park-ayran', name: 'Tisch Ayran', note: '', discountCents: 0,
    lines: [{ productId: 'ayran', name: 'Ayran', quantity: 1, unitPriceCents: 250, lineId: 'a1', extras: [], note: '', vatRate: 20 }],
  }
  const db = new Map<string, ParkedOrder>([[bosnaOrder.id, bosnaOrder], [ayran.id, ayran]])
  const storage = { ...ledger(), listParked: vi.fn(async () => [...db.values()]) }
  // Wie im Speicher: die Buchung entfernt nur die zugehörige Parkbestellung.
  const saveSale = vi.fn(async (request: SaleRequest) => {
    if (request.parkedOrderId) db.delete(request.parkedOrderId)
    return createSaleResult(request, 41)
  })
  // Reservierte Kartenzahlung, wie sie das Journal liefert (Anteil noch unbestätigt).
  const booked = createSaleRequest(bosnaOrder, 'bosna-karte',
    [{ method: 'card', amountCents: 490, tenderedCents: 490, confirmed: true }], bosnaOrder.id)
  const reserved: SaleRequest = { ...booked, payments: booked.payments.map(p => ({ ...p, confirmed: false })) }
  return { db, storage, saveSale, reserved, bosnaOrder, ayran }
}

it('schließt eine geparkte Bosna mit bestätigter Karte nach Neustart ohne neue Terminalbestätigung ab', async () => {
  const { db, storage, saveSale, reserved } = parkedBosnaStorage()
  const recoverCheckout = vi.fn().mockResolvedValue({ request: reserved, result: null, reserved: true, cardConfirmed: true })
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  // Richtige Bestellung, Zahlungsart und Betrag.
  expect(screen.get('#order-heading').text()).toBe('Bosna Theke')
  expect(screen.get('.order-line').text()).toContain('Bosna')
  const dialog = screen.get('.settlement')
  expect(dialog.text().replace(/\s/g, '')).toContain('KarteamTerminal€4,90')
  expect(dialog.text()).toContain('Terminalzahlung bestätigt')
  expect(dialog.text()).toContain('nicht erneut belasten')
  expect(dialog.find('#payment-card-confirmed').exists()).toBe(false)
  expect(dialog.text()).not.toContain('Baranteil')
  expect(screen.get('.settle').text()).toBe('Verkauf buchen')
  await screen.get('.settle').trigger('click')
  await flushPromises()
  // Genau eine Buchung mit ursprünglicher Buchungs- und Park-ID, ohne neue Reservierung oder Bestätigung.
  expect(saveSale).toHaveBeenCalledTimes(1)
  const [booked] = saveSale.mock.calls[0]!
  expect(booked).toMatchObject({ requestId: 'bosna-karte', parkedOrderId: 'park-bosna' })
  expect(booked.payments).toEqual([expect.objectContaining({ method: 'card', amountCents: 490, tenderedCents: 490, confirmed: true })])
  expect(storage.reserve).not.toHaveBeenCalled()
  expect(storage.confirmCard).not.toHaveBeenCalled()
  expect(storage.discard).not.toHaveBeenCalled()
  expect([...db.keys()]).toEqual(['park-ayran'])
  expect(screen.get('[role="status"]').text().replace(/\s/g, '')).toContain('Nr.41·€4,90·Karte')
  expect(screen.find('.order-line').exists()).toBe(false)
})

it('verlangt nach Neustart einer unklaren Kartenzahlung die Terminalprüfung vor der Buchung', async () => {
  const { storage, saveSale, reserved } = parkedBosnaStorage()
  const recoverCheckout = async () => ({ request: reserved, result: null, reserved: true, cardConfirmed: false })
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(screen.get('#order-heading').text()).toBe('Bosna Theke')
  expect(screen.get('.recovered-card').text()).toContain('letzte Transaktion prüfen')
  expect(screen.get('.settle').attributes('disabled')).toBeDefined()
  await screen.get('.settle').trigger('click')
  await flushPromises()
  expect(saveSale).not.toHaveBeenCalled()
  expect(screen.get('.product-button').attributes('disabled')).toBeDefined()
})

it('schützt die offene Bestellung bei fehlender oder abweichender Parkbestellung', async () => {
  const cases: Array<[string, (db: Map<string, ParkedOrder>, order: ParkedOrder) => void, string]> = [
    ['fehlt', db => { db.delete('park-bosna') }, 'Parkbestellung fehlt'],
    ['abweichend', (db, order) => { db.set(order.id, { ...order, discountCents: 50 }) }, 'weicht von der gesicherten Zahlung ab'],
    ['fremd', (db, order) => { db.set(order.id, { ...order, lines: [{ ...order.lines[0]!, quantity: 2 }] }) }, 'weicht von der gesicherten Zahlung ab'],
  ]
  for (const [name, change, message] of cases) {
    const { db, storage, saveSale, reserved, bosnaOrder } = parkedBosnaStorage()
    change(db, bosnaOrder)
    for (const current of [
      { request: reserved, result: null, reserved: true, cardConfirmed: true },
      { request: { ...reserved, payments: reserved.payments.map(p => ({ ...p, confirmed: true })) }, result: null },
    ]) {
      const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout: async () => current } })
      await flushPromises()
      expect(screen.get('[role="alertdialog"]').text(), name).toContain(message)
      expect(screen.find('.settlement').exists(), name).toBe(false)
      expect(screen.find('.workspace').exists(), name).toBe(false)
      screen.unmount()
    }
    expect(saveSale, name).not.toHaveBeenCalled()
    expect(storage.release, name).not.toHaveBeenCalled()
    expect(storage.discard, name).not.toHaveBeenCalled()
    expect(db.has('park-ayran'), name).toBe(true)
  }
})

it('setzt eine vorbereitete Alt-Kartenzahlung der Bosna ohne neue Reservierung fort', async () => {
  const { db, storage, saveSale, bosnaOrder } = parkedBosnaStorage()
  // Phase-2-Journal: Zahlung bereits bestätigt und vorbereitet, ohne tipCents.
  const prepared = createSaleRequest(bosnaOrder, 'alt-karte',
    [{ method: 'card', amountCents: 490, tenderedCents: 490, confirmed: true }], bosnaOrder.id)
  expect(prepared.payments[0]).not.toHaveProperty('tipCents')
  const recoverCheckout = vi.fn().mockResolvedValue({ request: prepared, result: null })
  const screen = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(screen.get('#order-heading').text()).toBe('Bosna Theke')
  expect(screen.get('[role="alert"]').text().replace(/\s/g, '')).toContain('Karte€4,90')
  expect(screen.get('.checkout-button').text()).toBe('Verkauf fortsetzen')
  expect(screen.get('.product-button').attributes('disabled')).toBeDefined()
  await Promise.all([screen.get('.checkout-button').trigger('click'), screen.get('.checkout-button').trigger('click')])
  await flushPromises()
  expect(saveSale).toHaveBeenCalledExactlyOnceWith(prepared, null)
  expect(storage.reserve).not.toHaveBeenCalled()
  expect(storage.confirmCard).not.toHaveBeenCalled()
  expect([...db.keys()]).toEqual(['park-ayran'])
  // Erneuter Start nach dem Verkauf: nur Kopie, keine weitere Buchung.
  screen.unmount()
  recoverCheckout.mockResolvedValue({ request: prepared, result: createSaleResult(prepared, 41) })
  const again = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(again.get('.recovery-help').text()).toContain('bereits gebucht')
  expect(saveSale).toHaveBeenCalledTimes(1)
})

it('zeigt den Wiener Kalendertag auch vor Mitternacht UTC', () => {
  vi.useFakeTimers()
  try {
    vi.setSystemTime(new Date('2026-12-20T23:05:00Z'))
    const time = setup().screen.get('time')
    expect(time.text()).toMatch(/Mo.*21.12.2026.*00:05/)
    expect(time.attributes('datetime')).toBe('2026-12-20T23:05:00.000Z')
  } finally {
    vi.useRealTimers()
  }
})

it('verlangt eine Bedienung und behält die Zuordnung nach Neustart der Reservierung', async () => {
  const { operations } = shiftStorage()
  await operations.openShift('shift', 1000)
  const staff = {
    list: vi.fn(async () => [{ id: 'm', name: 'Maria', active: true, role: 'mitarbeiter' as const, hasPin: false }]),
    verify: vi.fn(), save: vi.fn(),
  }
  const storage = { ...ledger(), operations: { ...operations, staff } }
  const saveSale = vi.fn()
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await flushPromises()
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await screen.get('.checkout-button').trigger('click')
  expect(screen.text()).toContain('Bitte oben einen Bediener wählen')
  const dialog = screen.get<HTMLDialogElement>('.topbar dialog')
  dialog.element.close = vi.fn()
  await dialog.get('.tiles button').trigger('click')
  await flushPromises()
  expect(staff.verify).toHaveBeenCalledWith('m', '')
  expect(screen.get('.topbar .operator').text()).toBe('Maria')
  await screen.get('.checkout-button').trigger('click')
  await screen.get('.quick-button').trigger('click')
  await screen.get('.confirm-button').trigger('click')
  await flushPromises()
  const request = storage.reserve.mock.calls[0]![0]
  expect(request.employeeId).toBe('m')
  screen.unmount()
  const recoverCheckout = async () => ({ request, reserved: true, result: null })
  const next = mount(RegisterScreen, { props: { storage, saveSale, recoverCheckout } })
  await flushPromises()
  expect(next.get('.topbar .operator').text()).toContain('Bediener wählen')
  await next.get('.settle').trigger('click')
  expect(saveSale).toHaveBeenCalledWith(expect.objectContaining({ employeeId: 'm' }), null)
})

it('öffnet die getestete Lade ohne Bestellung mit eigener Buchungs-ID', async () => {
  const { start, devices, operations, saveSale } = terminal(true)
  operations.getShift.mockResolvedValue({ shiftId: 1 })
  const screen = start()
  await flushPromises()
  const button = screen.get('.manual-drawer')
  await Promise.all([button.trigger('click'), button.trigger('click')])
  await flushPromises()
  expect(devices.openDrawer).toHaveBeenCalledExactlyOnceWith(false, { requestId: expect.any(String), saleId: undefined, employeeId: undefined })
  expect(saveSale).not.toHaveBeenCalled()
  expect(screen.text()).toContain('Öffnung der Lade prüfen.')
})

it.each([true, false])('sendet genau einen automatischen Kundenbeleg, Erfolg %s', async ok => {
  const { operations } = shiftStorage()
  await operations.openShift('shift', 100)
  const { devices } = terminal(true)
  const printReceipt = vi.fn()
  if (ok) printReceipt.mockResolvedValue(true)
  else printReceipt.mockRejectedValue('WARTESCHLANGE_UNKLAR: Ausgabe prüfen')
  const sale = {
    ...bosna, ...createSaleResult(bosna, 42), createdAt: '2026-04-04T10:00:00Z',
    business: { name: 'Stand Ost', address: 'Demo 1, Wien', registerId: 'DEMO' },
    isReversal: false, isReversed: false, reversalReason: null, reversedBySaleId: null,
  }
  const settings = { get: async () => ({ keyboard: 'auto', receiptPrint: 'direct' } as const), save: vi.fn() }
  const storage = { ...ledger(), getReceipt: async () => sale, operations: { ...operations, settings }, devices: { ...devices, printReceipt } }
  const saveSale = vi.fn(async (request: SaleRequest) => createSaleResult(request, 42))
  const screen = mount(RegisterScreen, { props: { storage, saveSale } })
  await flushPromises()
  await screen.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  await cash(screen)
  await flushPromises()
  await flushPromises()
  expect(printReceipt).toHaveBeenCalledExactlyOnceWith(42, 'original', expect.any(Array))
  expect(screen.get('.receipt-tools').text()).toContain(ok ? 'Kopie' : 'Beleg')
  expect(saveSale).toHaveBeenCalledOnce()
  if (!ok) {
    expect(screen.text()).toContain('Ausgabe prüfen')
    expect(devices.setDeviceTested).toHaveBeenCalledOnce()
  }
})
