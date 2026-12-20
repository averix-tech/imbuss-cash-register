// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import OrderOptions from '../app/components/register/OrderOptions.vue'
import { MAX_NOTE_LENGTH } from '../app/domain/register'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

it('fokussiert bei zu hohem Parkrabatt den Eurobetrag zur direkten Korrektur', async () => {
  const wrapper = mount(OrderOptions, {
    attachTo: document.body,
    props: { note: 'Abholung', discountCents: 700, subtotalCents: 490 },
  })
  await flushPromises()
  const field = wrapper.get<HTMLInputElement>('#order-options-euro').element
  expect(document.activeElement).toBe(field)
  expect(field.selectionStart).toBe(0)
  expect(field.selectionEnd).toBe(field.value.length)
})

it('speichert Bestellnotiz und festen Rabatt mit Kommaeingabe', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: 'Abholung', discountCents: 0, subtotalCents: 2870 },
  })

  expect(wrapper.get('[role="dialog"]').attributes('aria-modal')).toBe('true')
  const note = wrapper.get('#order-options-note')
  expect(note.attributes('maxlength')).toBe(String(MAX_NOTE_LENGTH))
  expect((note.element as HTMLTextAreaElement).value).toBe('Abholung')
  await note.setValue('Tisch 4')

  await wrapper.get('[data-mode="fixed"]').trigger('click')
  const euro = wrapper.get('#order-options-euro')
  await euro.setValue('')
  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('[role="alert"]').text()).toContain('Eurobetrag')

  await euro.setValue('1,50')
  expect(normalize(wrapper.text())).toContain('- € 1,50')
  expect(normalize(wrapper.text())).toContain('€ 27,20')
  await wrapper.get('.primary-button').trigger('click')

  expect(wrapper.emitted('save')).toEqual([[{ note: 'Tisch 4', discountCents: 150 }]])
})

it('berechnet prozentuale Rabatte über die Domänenfunktion und bietet Voreinstellungen', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 2870 },
  })

  await wrapper.get('[data-mode="percent"]').trigger('click')
  await wrapper.get('#order-options-percent').setValue('10')
  expect(normalize(wrapper.text())).toContain('- € 2,87')
  expect(normalize(wrapper.text())).toContain('€ 25,83')

  await wrapper.get('[aria-label="Rabatt 20 Prozent"]').trigger('click')
  expect((wrapper.get('#order-options-percent').element as HTMLInputElement).value).toBe('20')
  expect(normalize(wrapper.text())).toContain('- € 5,74')
  await wrapper.get('.primary-button').trigger('click')
  expect(wrapper.emitted('save')).toEqual([[{ note: '', discountCents: 574 }]])
})

it('weist ungültige Prozentwerte und zu hohe Rabatte ab', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 2870 },
  })

  await wrapper.get('[data-mode="percent"]').trigger('click')
  await wrapper.get('#order-options-percent').setValue('x')
  expect(wrapper.get('[role="alert"]').text()).toContain('Prozentsatz')
  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()

  await wrapper.get('[data-mode="fixed"]').trigger('click')
  await wrapper.get('#order-options-euro').setValue('28,70')
  expect(wrapper.get('[role="alert"]').text()).toMatch(/kleiner/i)
  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()

  await wrapper.get('#order-options-euro').setValue('0,005')
  expect(wrapper.get('[role="alert"]').text()).toContain('Nachkommastellen')
  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
})

it('setzt den Rabatt auf null zurück und initialisiert vorhandene feste Rabatte', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: 'Mitnehmen', discountCents: 100, subtotalCents: 2870 },
  })

  expect((wrapper.get('#order-options-euro').element as HTMLInputElement).value).toBe('1,00')
  await wrapper.get('[data-mode="none"]').trigger('click')
  expect(normalize(wrapper.text())).toContain('€ 0,00')
  await wrapper.get('.primary-button').trigger('click')
  expect(wrapper.emitted('save')).toEqual([[{ note: 'Mitnehmen', discountCents: 0 }]])
})

it('bricht ab und zeigt Fehler sowie Busy-Zustand korrekt an', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 2870 },
  })

  await wrapper.get('.secondary-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('cancel')).toHaveLength(2)
  expect(wrapper.emitted('save')).toBeUndefined()

  await wrapper.setProps({ busy: true, error: 'Speicher voll.' })
  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.primary-button').text()).toContain('Wird gespeichert')
  expect(wrapper.text()).toContain('Speicher voll.')
  await wrapper.get('.primary-button').trigger('click')
  expect(wrapper.emitted('save')).toBeUndefined()
})

it('übernimmt dreistellige Prozentwerte nicht verkürzt und lehnt 100 % sichtbar ab', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 320 },
  })

  await wrapper.get('[data-mode="percent"]').trigger('click')
  const percent = wrapper.get('#order-options-percent')
  expect(percent.attributes('maxlength')).toBeUndefined()

  for (const value of ['100', '150', '999', '0100']) {
    await percent.setValue(value)
    expect((percent.element as HTMLInputElement).value).toBe(value)
    expect(wrapper.get('[role="alert"]').text()).toContain('höchstens 99 Prozent')
    expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
    await wrapper.get('.primary-button').trigger('click')
  }
  await percent.setValue('')
  expect(wrapper.get('[role="alert"]').text()).toContain('Prozentsatz')
  await percent.setValue('1 0')
  expect(wrapper.get('[role="alert"]').text()).toContain('0 bis 99')
  expect(wrapper.emitted('save')).toBeUndefined()

  await percent.setValue('99')
  expect(wrapper.find('[role="alert"]').exists()).toBe(false)
})

it('erklärt beim Prozentrabatt, dass er als fester Eurobetrag bestehen bleibt', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 320 },
  })

  await wrapper.get('[data-mode="percent"]').trigger('click')
  await wrapper.get('#order-options-percent').setValue('10')
  const hint = normalize(wrapper.get('.percent-hint').text())
  expect(hint).toContain('fester Eurobetrag')
  expect(hint).toContain('€ 0,32')
  expect(hint).toContain('späteren Mengenänderungen unverändert')
  await wrapper.get('.primary-button').trigger('click')
  expect(wrapper.emitted('save')).toEqual([[{ note: '', discountCents: 32 }]])
})

it('lehnt Euro-Rabatte mit Binnenleerzeichen oder unsichtbaren Zeichen ab', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 2870 },
  })

  await wrapper.get('[data-mode="fixed"]').trigger('click')
  const euro = wrapper.get('#order-options-euro')
  for (const value of ['1 5', '1 0', '1 2,0 0', '1 5', '1​5', '​']) {
    await euro.setValue(value)
    expect(wrapper.get('[role="alert"]').text()).toMatch(/Eurobetrag/)
    expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
    await wrapper.get('.primary-button').trigger('click')
  }
  expect(wrapper.emitted('save')).toBeUndefined()

  await euro.setValue('  1,50 ')
  await wrapper.get('.primary-button').trigger('click')
  expect(wrapper.emitted('save')).toEqual([[{ note: '', discountCents: 150 }]])
})

it('hält Vorschau und Aktionen fest und scrollt nur den Inhalt', async () => {
  const wrapper = mount(OrderOptions, {
    props: { note: '', discountCents: 0, subtotalCents: 2870 },
  })
  const card = wrapper.get('.dialog-card')
  // Reihenfolge: Kopf, scrollbarer Inhalt, fester Aktionsbereich mit „Übernehmen“.
  const children = Array.from(card.element.children).map(child => child.className)
  expect(children[0]).toContain('dialog-head')
  expect(children[1]).toContain('dialog-body')
  expect(children.at(-2)).toContain('dialog-summary')
  expect(children.at(-1)).toContain('dialog-actions')
  expect(normalize(card.get('.dialog-summary').text())).toContain('Neue Gesamtsumme')
  expect(card.find('.dialog-body .preview').exists()).toBe(false)
  expect(card.get('.dialog-actions .primary-button').exists()).toBe(true)
  expect(card.find('.dialog-body .primary-button').exists()).toBe(false)
})
