// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import PaymentDialog from '../app/components/register/PaymentDialog.vue'
import type { Payment, VatBreakdown } from '../app/domain/register'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const totalCents = 2770
const vatGroups: VatBreakdown[] = [
  { vatRate: 10, grossCents: 1930, netCents: 1755, vatCents: 175 },
  { vatRate: 20, grossCents: 840, netCents: 700, vatCents: 140 },
]

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

function mountDialog(extraProps: Record<string, unknown> = {}) {
  return mount(PaymentDialog, {
    props: { totalCents, vatGroups, ...extraProps },
  })
}

it('zeigt Gesamtsumme und USt-Aufschlüsselung nachvollziehbar an', () => {
  const wrapper = mountDialog()

  expect(wrapper.get('[role="dialog"]').attributes('aria-modal')).toBe('true')
  const text = normalize(wrapper.text())
  expect(text).toContain('€ 27,70')
  expect(text).toContain('10 %')
  expect(text).toContain('€ 19,30')
  expect(text).toContain('€ 17,55')
  expect(text).toContain('€ 1,75')
  expect(text).toContain('20 %')
  expect(text).toContain('€ 8,40')
  expect(text).toContain('€ 7,00')
  expect(text).toContain('€ 1,40')
})

it('berechnet Barzahlung mit Kommaeingabe, offenem Betrag und Rückgeld', async () => {
  const wrapper = mountDialog()
  const confirm = wrapper.get('.confirm-button')

  expect(confirm.text()).toBe('Barzahlung bestätigen')
  expect(confirm.attributes('disabled')).toBeDefined()
  expect(normalize(wrapper.get('.open-amount').text())).toContain('€ 27,70')

  await wrapper.get('#payment-cash-given').setValue('20')
  expect(normalize(wrapper.get('.open-amount').text())).toContain('€ 7,70')
  expect(confirm.attributes('disabled')).toBeDefined()

  await wrapper.get('#payment-cash-given').setValue('30,50')
  expect(normalize(wrapper.get('.change-amount').text())).toContain('€ 2,80')
  expect(wrapper.find('.open-amount').exists()).toBe(false)
  expect(confirm.attributes('disabled')).toBeUndefined()

  await confirm.trigger('click')
  expect(wrapper.emitted('confirm')).toEqual([[
    [{ method: 'cash', amountCents: 2770, tenderedCents: 3050, confirmed: true }],
  ]])
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('confirm')).toHaveLength(1)
})

it('setzt mit Passend und Schnellbeträgen das Bargeld', async () => {
  const wrapper = mountDialog()

  await wrapper.get('[aria-label="20 Euro gegeben"]').trigger('click')
  expect((wrapper.get('#payment-cash-given').element as HTMLInputElement).value).toBe('20,00')
  expect(normalize(wrapper.get('.open-amount').text())).toContain('€ 7,70')

  await wrapper.get('.quick-button').trigger('click')
  expect((wrapper.get('#payment-cash-given').element as HTMLInputElement).value).toBe('27,70')
  expect(normalize(wrapper.get('.change-amount').text())).toContain('€ 0,00')

  await wrapper.get('.confirm-button').trigger('click')
  expect(wrapper.emitted('confirm')).toEqual([[
    [{ method: 'cash', amountCents: 2770, tenderedCents: 2770, confirmed: true }],
  ]])
})

it('verlangt für Karte eine ausdrückliche Bestätigung ohne Terminalaktion oder Kartendaten', async () => {
  const wrapper = mountDialog()

  await wrapper.get('[data-mode="card"]').trigger('click')
  expect(wrapper.text()).toContain('externen Terminal')
  expect(wrapper.text()).toContain('keine Kartendaten')
  expect(wrapper.find('#payment-card-amount').exists()).toBe(false)
  expect(wrapper.find('#payment-cash-given').exists()).toBe(false)
  expect(normalize(wrapper.get('.open-amount').text())).toContain('€ 27,70')

  const confirm = wrapper.get('.confirm-button')
  expect(confirm.text()).toBe('Kartenzahlung bestätigen')
  expect(confirm.attributes('disabled')).toBeDefined()

  const checkbox = wrapper.get('#payment-card-confirmed')
  await checkbox.setValue(true)
  expect(confirm.attributes('disabled')).toBeUndefined()
  expect(normalize(wrapper.get('.change-amount').text())).toContain('€ 27,70')

  await confirm.trigger('click')
  expect(wrapper.emitted('confirm')).toEqual([[
    [{ method: 'card', amountCents: 2770, tenderedCents: 2770, confirmed: true }],
  ]])
})

it('teilt Bar und Karte auf und berechnet Rest und Rückgeld', async () => {
  const wrapper = mountDialog()

  await wrapper.get('[data-mode="split"]').trigger('click')
  expect(wrapper.get('[role="alert"]').text()).toContain('Kartenanteil')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('#payment-card-confirmed').attributes('disabled')).toBeDefined()

  await wrapper.get('#payment-card-amount').setValue('10,00')
  expect(normalize(wrapper.text())).toContain('Bar zu zahlen: € 17,70')
  expect(normalize(wrapper.get('.split-row').text())).toContain('€ 10,00')
  expect(wrapper.get('#payment-card-confirmed').attributes('disabled')).toBeUndefined()

  await wrapper.get('#payment-card-confirmed').setValue(true)
  expect(wrapper.get('.card-status-row').text()).toContain('bestätigt')
  expect(wrapper.get('.card-status-row').text()).not.toContain('noch nicht')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()

  await wrapper.get('#payment-cash-given').setValue('10')
  expect(normalize(wrapper.get('.open-amount').text())).toContain('€ 7,70')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()

  await wrapper.get('#payment-cash-given').setValue('20,00')
  expect(normalize(wrapper.get('.change-amount').text())).toContain('€ 2,30')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeUndefined()
  await wrapper.get('.confirm-button').trigger('click')

  const payments = wrapper.emitted('confirm')?.[0]?.[0] as Payment[]
  expect(payments).toEqual([
    { method: 'cash', amountCents: 1770, tenderedCents: 2000, confirmed: true },
    { method: 'card', amountCents: 1000, tenderedCents: 1000, confirmed: true },
  ])
})

it('setzt die Kartenbestätigung bei Änderung des Kartenbetrags zurück', async () => {
  const wrapper = mountDialog()

  await wrapper.get('[data-mode="split"]').trigger('click')
  await wrapper.get('#payment-card-amount').setValue('10,00')
  const checkbox = wrapper.get('#payment-card-confirmed')
  await checkbox.setValue(true)
  expect((checkbox.element as HTMLInputElement).checked).toBe(true)
  expect(wrapper.get('.card-status-row').text()).toContain('bestätigt')

  await wrapper.get('#payment-cash-given').setValue('20')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeUndefined()

  await wrapper.get('#payment-card-amount').setValue('12,00')
  expect((checkbox.element as HTMLInputElement).checked).toBe(false)
  expect(wrapper.get('.card-status-row').text()).toContain('noch nicht bestätigt')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()
  expect(normalize(wrapper.text())).toContain('Bar zu zahlen: € 15,70')

  await wrapper.get('#payment-card-amount').setValue('27,70')
  expect(wrapper.get('[role="alert"]').text()).toMatch(/kleiner/i)
  expect(wrapper.get('#payment-card-confirmed').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()

  await wrapper.get('#payment-card-amount').setValue('0,00')
  expect(wrapper.get('[role="alert"]').text()).toContain('größer als 0')
  await wrapper.get('#payment-card-amount').setValue('abc')
  expect(wrapper.get('[role="alert"]').text()).toContain('gültigen Eurobetrag')

  await wrapper.get('#payment-card-amount').setValue('12,00')
  await wrapper.get('#payment-card-confirmed').setValue(true)
  await wrapper.get('.confirm-button').trigger('click')
  expect(wrapper.emitted('confirm')).toEqual([[
    [
      { method: 'cash', amountCents: 1570, tenderedCents: 2000, confirmed: true },
      { method: 'card', amountCents: 1200, tenderedCents: 1200, confirmed: true },
    ],
  ]])
})

it('deaktiviert Bestätigung während des Speicherns und zeigt Fehler und Abbrechen', async () => {
  const wrapper = mountDialog()
  await wrapper.get('#payment-cash-given').setValue('27,70')

  await wrapper.setProps({ busy: true })
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.confirm-button').text()).toBe('Wird gespeichert …')
  expect(wrapper.get('.cancel-button').attributes('disabled')).toBeDefined()
  await wrapper.get('.confirm-button').trigger('click')
  expect(wrapper.emitted('confirm')).toBeUndefined()

  await wrapper.setProps({ busy: false, error: 'Speicher voll.' })
  expect(wrapper.get('[role="alert"]').text()).toContain('Speicher voll.')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeUndefined()
  await wrapper.get('.cancel-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('cancel')).toHaveLength(2)
})

it('weist ungültige Bargeldeingaben ab', async () => {
  const wrapper = mountDialog()
  await wrapper.get('#payment-cash-given').setValue('12,345')
  expect(wrapper.get('[role="alert"]').text()).toContain('Bargeldbetrag')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()
  await wrapper.get('#payment-cash-given').setValue('-5')
  expect(wrapper.get('[role="alert"]').text()).toContain('Bargeldbetrag')
})
