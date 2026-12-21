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

  expect(confirm.text()).toBe('Zahlung vorbereiten')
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
  expect(wrapper.emitted('reserve')).toEqual([[
    [{ method: 'cash', amountCents: 2770, tenderedCents: 3050, confirmed: false }],
  ]])
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('reserve')).toHaveLength(1)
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
  expect(wrapper.emitted('reserve')).toEqual([[
    [{ method: 'cash', amountCents: 2770, tenderedCents: 2770, confirmed: false }],
  ]])
})

it('reserviert Karte ohne vorzeitige Terminalbestätigung', async () => {
  const wrapper = mountDialog()
  await wrapper.get('[data-mode="card"]').trigger('click')
  expect(wrapper.text()).toContain('externen Terminal')
  expect(wrapper.text()).toContain('keine Kartendaten')
  expect(wrapper.find('#payment-card-confirmed').exists()).toBe(false)
  expect(wrapper.find('#payment-cash-given').exists()).toBe(false)
  await wrapper.get('.confirm-button').trigger('click')
  expect(wrapper.emitted('reserve')).toEqual([[
    [{ method: 'card', amountCents: 2770, tenderedCents: 2770, confirmed: false }],
  ]])
})

it('reserviert exakt die eingegebene Aufteilung und prüft das Bargeld', async () => {
  const wrapper = mountDialog()
  await wrapper.get('[data-mode="split"]').trigger('click')
  const confirm = wrapper.get('.confirm-button')
  const amount = wrapper.get('#payment-card-amount')
  for (const invalid of ['1 5', '1 2,0 0', '27,70', '0', 'abc', '1,234']) {
    await amount.setValue(invalid)
    expect(wrapper.get('[role="alert"]').text()).not.toBe('')
    expect(confirm.attributes('disabled')).toBeDefined()
  }
  await amount.setValue('10,00')
  expect(normalize(wrapper.text())).toContain('Bar zu zahlen: € 17,70')
  await wrapper.get('#payment-cash-given').setValue('10')
  expect(normalize(wrapper.get('.open-amount').text())).toContain('€ 7,70')
  expect(confirm.attributes('disabled')).toBeDefined()
  await wrapper.get('#payment-cash-given').setValue('20,00')
  expect(normalize(wrapper.get('.change-amount').text())).toContain('€ 2,30')
  await amount.setValue('12,00')
  expect(normalize(wrapper.get('.change-amount').text())).toContain('€ 4,30')
  await confirm.trigger('click')
  const payments = wrapper.emitted('reserve')?.[0]?.[0] as Payment[]
  expect(payments).toEqual([
    { method: 'cash', amountCents: 1570, tenderedCents: 2000, confirmed: false },
    { method: 'card', amountCents: 1200, tenderedCents: 1200, confirmed: false },
  ])
})

it('deaktiviert Bestätigung während des Speicherns und zeigt Fehler und Abbrechen', async () => {
  const wrapper = mountDialog()
  await wrapper.get('#payment-cash-given').setValue('27,70')

  await wrapper.setProps({ busy: true })
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.confirm-button').text()).toBe('Wird gespeichert …')
  expect(wrapper.get('.cancel-button').attributes('disabled')).toBeDefined()
  await wrapper.get('.confirm-button').trigger('click')
  expect(wrapper.emitted('reserve')).toBeUndefined()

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
  await wrapper.get('#payment-cash-given').setValue('1 5')
  expect(wrapper.get('.confirm-button').attributes('disabled')).toBeDefined()
  await wrapper.get('#payment-cash-given').setValue('-5')
  expect(wrapper.get('[role="alert"]').text()).toContain('Bargeldbetrag')
})

it('bucht „Stimmt so“ nur auf ausdrückliche Auswahl und setzt es bei Betragsänderung zurück', async () => {
  const dialog = mountDialog({ totalCents: 950 })
  await dialog.get('#payment-cash-given').setValue('10')
  await dialog.get('.tip-button').trigger('click')
  expect(normalize(dialog.get('.change-amount').text())).toContain('€ 0,00')
  await dialog.get('#payment-cash-given').setValue('20')
  expect(dialog.get('.tip-button').attributes('aria-pressed')).toBe('false')
  await dialog.get('#payment-cash-given').setValue('10')
  await dialog.get('.tip-button').trigger('click')
  await dialog.get('.confirm-button').trigger('click')
  expect(dialog.emitted('reserve')).toEqual([[[
    { method: 'cash', amountCents: 950, tenderedCents: 1000, tipCents: 50, confirmed: false },
  ]]])
})

it.each([100, 200])('übernimmt einen %i-Euro-Schein', async amount => {
  const dialog = mountDialog()
  await dialog.get(`[aria-label="${amount} Euro gegeben"]`).trigger('click')
  expect(dialog.get<HTMLInputElement>('#payment-cash-given').element.value).toBe(amount + ',00')
})

it('bedient beide Felder über den festen Ziffernblock', async () => {
  const dialog = mountDialog()
  const key = (label: string) => dialog.findAll('.num-pad button').find(b => b.text() === label)!.trigger('click')
  await key('2')
  await key('00')
  const cash = dialog.get<HTMLInputElement>('#payment-cash-given')
  expect(cash.element.value).toBe('200')
  await dialog.get('[data-mode=split]').trigger('click')
  const card = dialog.get<HTMLInputElement>('#payment-card-amount')
  await card.trigger('focus')
  await key('7')
  await key(',')
  await key('5')
  expect(card.element.value).toBe('7,5')
  expect(cash.element.value).toBe('200')
})

it.each(['cash', 'split'])('rechnet USD in %s abgerundet in Eurocent um', async mode => {
  const wrapper = mountDialog({ currencies: [{ code: 'USD', name: 'Dollar', active: true, rate: 9123 }] })
  if (mode === 'split') {
    await wrapper.get('[data-mode=split]').trigger('click')
    await wrapper.get('#payment-card-amount').setValue('10')
  }
  await wrapper.get('select[aria-label=Währung]').setValue('USD')
  await wrapper.get('#payment-cash-given').setValue('40,01')
  await wrapper.get('.confirm-button').trigger('click')
  const payments = wrapper.emitted('reserve')?.[0]?.[0] as Payment[]
  expect(payments[0]).toMatchObject({
    amountCents: mode === 'cash' ? 2770 : 1770, tenderedCents: 3650,
    foreign: { currency: 'USD', units: 4001, rate: 9123 },
  })
})
