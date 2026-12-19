// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import SalesHistory from '../app/components/register/SalesHistory.vue'
import type { Payment, SaleLine } from '../app/domain/register'
import type { SaleHistoryEntry } from '../app/components/register/types'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

const lines: SaleLine[] = [
  {
    lineId: 'k-1',
    productId: 'kaesekrainer',
    name: 'Käsekrainer',
    unitPriceCents: 450,
    quantity: 2,
    extras: [{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }],
    note: 'Scharf',
    vatRate: 10,
  },
  {
    lineId: 'd-1',
    productId: 'duerum',
    name: 'Dürüm',
    unitPriceCents: 650,
    quantity: 1,
    extras: [{ id: 'extra-fleisch', name: 'Extra Fleisch', priceCents: 200 }],
    note: '',
    vatRate: 10,
  },
  {
    lineId: 'c-1',
    productId: 'cola',
    name: 'Cola',
    unitPriceCents: 290,
    quantity: 3,
    extras: [],
    note: '',
    vatRate: 20,
  },
]

const payments: Payment[] = [
  { method: 'cash', amountCents: 1000, tenderedCents: 2000, confirmed: true },
  { method: 'card', amountCents: 1770, tenderedCents: 1770, confirmed: true },
]

function makeSale(overrides: Partial<SaleHistoryEntry> = {}): SaleHistoryEntry {
  return {
    saleId: 7,
    timestamp: '19.12.2026 12:30',
    lines,
    note: 'Abholung',
    discountCents: 100,
    payments,
    totalCents: 2770,
    changeCents: 1000,
    reversed: false,
    ...overrides,
  }
}

it('zeigt abgeschlossene Verkäufe mit Positionen, Extras, Notizen und Zahlungsdetails', () => {
  const reversed = makeSale({
    saleId: 8,
    lines: [],
    note: '',
    discountCents: 0,
    payments: [{ method: 'cash', amountCents: 450, tenderedCents: 450, confirmed: true }],
    totalCents: 450,
    reversed: true,
    reversalReason: 'Kunde hat storniert',
  })
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale(), reversed] },
  })

  expect(wrapper.get('[role="dialog"]').attributes('aria-modal')).toBe('true')
  expect(wrapper.text()).toContain('Verkaufsverlauf')
  const active = wrapper.get('[data-sale-id="7"]')
  const activeText = normalize(active.text())
  expect(activeText).toContain('Verkauf Nr. 7')
  expect(activeText).toContain('2× Käsekrainer')
  expect(activeText).toContain('€ 11,00')
  expect(activeText).toContain('Extra Käse (€ 1,00)')
  expect(activeText).toContain('Notiz: Scharf')
  expect(activeText).toContain('Bestellnotiz: Abholung')
  expect(activeText).toContain('Rabatt: - € 1,00')
  expect(activeText).toContain('Bar: € 10,00')
  expect(activeText).toContain('gegeben € 20,00')
  expect(activeText).toContain('Rückgeld € 10,00')
  expect(activeText).toContain('Karte: € 17,70')
  expect(activeText).toContain('am Terminal bestätigt')
  expect(activeText).toContain('€ 27,70')

  const reversedCard = wrapper.get('[data-sale-id="8"]')
  expect(reversedCard.text()).toContain('Storniert')
  expect(reversedCard.text()).toContain('Kunde hat storniert')
  expect(reversedCard.find('.storno-button').exists()).toBe(false)
})

it('bricht eine Storno-Bestätigung ohne Grund oder über Abbrechen folgenlos ab', async () => {
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()] },
  })

  await wrapper.get('[aria-label="Verkauf Nr. 7 stornieren"]').trigger('click')
  const dialog = wrapper.get('[role="alertdialog"]')
  expect(dialog.text()).toContain('Verkauf Nr. 7 stornieren?')
  expect(dialog.text()).toContain('Pflichtfeld')
  const confirm = wrapper.get('.confirm-storno')
  expect(confirm.attributes('disabled')).toBeDefined()

  await wrapper.get('#storno-reason').setValue('   ')
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('reverse')).toBeUndefined()

  await wrapper.get('#storno-reason').setValue('Falsche Bestellung')
  expect(confirm.attributes('disabled')).toBeUndefined()
  await wrapper.get('.cancel-storno').trigger('click')
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)
  expect(wrapper.emitted('reverse')).toBeUndefined()

  await wrapper.get('[aria-label="Verkauf Nr. 7 stornieren"]').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)
  expect(wrapper.emitted('reverse')).toBeUndefined()
})

it('bestätigt Storno nur einmal mit Pflichtgrund und lässt den Originalverkauf bestehen', async () => {
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()] },
  })

  await wrapper.get('[aria-label="Verkauf Nr. 7 stornieren"]').trigger('click')
  await wrapper.get('#storno-reason').setValue('  Kunde storniert  ')
  const confirm = wrapper.get('.confirm-storno')
  await confirm.trigger('click')

  expect(wrapper.emitted('reverse')).toEqual([[{ saleId: 7, reason: 'Kunde storniert' }]])
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('reverse')).toHaveLength(1)

  const activeText = normalize(wrapper.get('[data-sale-id="7"]').text())
  expect(activeText).toContain('Verkauf Nr. 7')
  expect(activeText).toContain('Bar: € 10,00')
  expect(activeText).toContain('Karte: € 17,70')
})

it('deaktiviert Storno während des Speicherns und zeigt Fehler sowie leeren Verlauf', async () => {
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()], busy: true, error: 'Datenbank gesperrt.' },
  })

  expect(wrapper.get('.storno-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.secondary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('[role="alert"]').text()).toContain('Datenbank gesperrt.')
  await wrapper.get('.secondary-button').trigger('click')
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.setProps({ sales: [], busy: false, error: '' })
  expect(wrapper.text()).toContain('Noch keine abgeschlossenen Verkäufe')
  await wrapper.get('.secondary-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toHaveLength(2)
})
