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
