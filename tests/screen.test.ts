// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import RegisterScreen from '../app/components/RegisterScreen.vue'
import type { SaleRequest, SaleResult } from '../app/domain/register'

enableAutoUnmount(afterEach)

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
  await Promise.all([checkout.trigger('click'), checkout.trigger('click')])
  await add('Ayran')
  expect(saveSale).toHaveBeenCalledTimes(1)
  expect(total()).toBe('€3,80')
  expect(checkout.attributes('disabled')).toBeDefined()
  confirm({ saleId: 7, totalCents: 380 })
  await flushPromises()
  expect(total()).toBe('€0,00')
  expect(screen.get('[role="status"]').text()).toContain('Nr. 7')
  expect(screen.find('.order-line').exists()).toBe(false)
})

it('erhält bei Fehlern Bestellung und Buchungs-ID bis zur nächsten Änderung', async () => {
  const { screen, saveSale, checkout, add, total } = setup()
  saveSale.mockRejectedValue(new Error('Speicher voll'))
  await add('Ayran')
  await checkout.trigger('click')
  await flushPromises()
  expect(screen.get('[role="alert"]').text()).toContain('Speicher voll')
  expect(total()).toBe('€2,50')
  await checkout.trigger('click')
  await flushPromises()
  await add('Pommes')
  await checkout.trigger('click')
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
  await screen.get('.checkout-button').trigger('click')
  await flushPromises()
  expect(screen.get('[role="alertdialog"]').text()).toContain('Die Datenbank ist gesperrt.')
  expect(screen.find('.workspace').exists()).toBe(false)
  await screen.get('.retry').trigger('click')
  await flushPromises()
  expect(screen.get('.order-line').text()).toContain('Käsekrainer')
})

it('setzt nach Neuladen ausschließlich den offenen Vorgang mit seiner ID fort', async () => {
  const saveSale = vi.fn().mockResolvedValue({ saleId: 1, totalCents: 490 })
  const request = {
    requestId: 'original',
    lines: [{ productId: 'bosna', name: 'Bosna', quantity: 1, unitPriceCents: 490 }],
  }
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
  await screen.get('.checkout-button').trigger('click')
  const [request] = saveSale.mock.calls[0]
  screen.unmount()
  recoverCheckout.mockResolvedValue({ request, result: { saleId: 17, totalCents: 450 } })
  const reloaded = mount(RegisterScreen, { props })
  expect(reloaded.find('.product-button').exists()).toBe(false)
  await flushPromises()
  expect(reloaded.get('[role="status"]').text()).toContain('Nr. 17')
  expect(reloaded.get('.product-button').attributes('disabled')).toBeDefined()
  await reloaded.get('.checkout-button').trigger('click')
  expect(saveSale).toHaveBeenCalledTimes(1)
  await reloaded.get('.product-button').trigger('click')
  await reloaded.get('.checkout-button').trigger('click')
  expect(saveSale.mock.calls[1][1]).toBe(request.requestId)
  expect(saveSale.mock.calls[1][0].requestId).not.toBe(request.requestId)
})
