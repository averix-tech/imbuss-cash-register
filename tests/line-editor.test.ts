// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import LineEditor from '../app/components/register/LineEditor.vue'
import { MAX_NOTE_LENGTH, type ProductExtra, type SaleLine } from '../app/domain/register'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const extraKase: ProductExtra = { id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }
const extraScharf: ProductExtra = { id: 'scharf', name: 'Scharf', priceCents: 0 }
const availableExtras: ProductExtra[] = [extraKase, extraScharf]

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

function makeLine(overrides: Partial<SaleLine> = {}): SaleLine {
  return {
    lineId: 'k-1',
    productId: 'kaesekrainer',
    name: 'Käsekrainer',
    unitPriceCents: 450,
    quantity: 2,
    extras: [],
    note: '',
    vatRate: 10,
    ...overrides,
  }
}

it('wählt verfügbare Extras und Positionsnotiz aus und emittiert die Änderung', async () => {
  const wrapper = mount(LineEditor, {
    props: { line: makeLine(), availableExtras },
  })

  expect(wrapper.get('[role="dialog"]').attributes('aria-modal')).toBe('true')
  expect(normalize(wrapper.text())).toContain('Käsekrainer')
  expect(normalize(wrapper.text())).toContain('Grundpreis € 4,50')
  expect(normalize(wrapper.text())).toContain('Menge 2')
  expect(normalize(wrapper.text())).toContain('€ 9,00')

  const options = wrapper.findAll('.extra-option')
  expect(options).toHaveLength(2)
  expect(options[0].attributes('aria-pressed')).toBe('false')
  expect(options[1].text()).toContain('kostenlos')

  await options[0].trigger('click')
  expect(options[0].attributes('aria-pressed')).toBe('true')
  expect(normalize(wrapper.text())).toContain('€ 5,50')
  expect(normalize(wrapper.text())).toContain('€ 11,00')

  const textarea = wrapper.get('textarea')
  expect(textarea.attributes('maxlength')).toBe(String(MAX_NOTE_LENGTH))
  await textarea.setValue('Ohne Zwiebel')
  await wrapper.get('.save-button').trigger('click')

  expect(wrapper.emitted('save')).toEqual([[
    {
      lineId: 'k-1',
      extras: [{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }],
      note: 'Ohne Zwiebel',
    },
  ]])
})

it('zeigt bestehende Extras inklusive nicht gelisteter Katalogwerte als ausgewählt', async () => {
  const altExtra: ProductExtra = { id: 'alt', name: 'Altes Extra', priceCents: 30 }
  const line = makeLine({ extras: [extraKase, altExtra] })
  const wrapper = mount(LineEditor, {
    props: { line, availableExtras: [extraKase, extraScharf] },
  })

  const options = wrapper.findAll('.extra-option')
  expect(options).toHaveLength(3)
  expect(options[0].attributes('aria-pressed')).toBe('true')
  expect(options[2].attributes('aria-pressed')).toBe('true')
  expect(options[2].text()).toContain('Altes Extra')

  await options[0].trigger('click')
  await options[2].trigger('click')
  await wrapper.get('.save-button').trigger('click')

  expect(wrapper.emitted('save')).toEqual([[
    { lineId: 'k-1', extras: [], note: '' },
  ]])
})

it('bricht mit Abbrechen, Schließen und Escape ab und respektiert busy', async () => {
  const wrapper = mount(LineEditor, {
    props: { line: makeLine(), availableExtras },
  })

  await wrapper.get('.secondary-button').trigger('click')
  await wrapper.get('[aria-label="Dialog schließen"]').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('cancel')).toHaveLength(3)
  expect(wrapper.emitted('save')).toBeUndefined()

  await wrapper.setProps({ busy: true, error: 'Speichern nicht möglich.' })
  expect(wrapper.get('.save-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.secondary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('[role="alert"]').text()).toContain('Speichern nicht möglich.')
  await wrapper.get('.save-button').trigger('click')
  expect(wrapper.emitted('save')).toBeUndefined()
})

it('zeigt einen Hinweis, wenn keine Extras verfügbar sind', () => {
  const wrapper = mount(LineEditor, {
    props: { line: makeLine(), availableExtras: [] },
  })
  expect(wrapper.text()).toContain('keine Extras hinterlegt')
  expect(wrapper.findAll('.extra-option')).toHaveLength(0)
})

it('trennt lange Extranamen und Aufpreis in eigene Bereiche derselben Taste', () => {
  const longExtra: ProductExtra = { id: 'knoblauchmayo', name: 'Knoblauchmayonnaise', priceCents: 100 }
  const wrapper = mount(LineEditor, { props: { line: makeLine(), availableExtras: [longExtra, extraScharf] } })
  const options = wrapper.findAll('.extra-option')
  expect(options).toHaveLength(2)
  expect(options[0]!.get('.extra-name').text()).toBe('Knoblauchmayonnaise')
  expect(normalize(options[0]!.get('.extra-price').text())).toBe('+ € 1,00')
  expect(options[1]!.text()).not.toContain('Knoblauchmayonnaise')
})
