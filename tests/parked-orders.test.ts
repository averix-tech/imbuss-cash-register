// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import ParkedOrders from '../app/components/register/ParkedOrders.vue'
import type { OrderDraft, ParkedOrder, SaleLine } from '../app/domain/register'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

function makeLine(overrides: Partial<SaleLine> = {}): SaleLine {
  return {
    lineId: 'k-1',
    productId: 'kaesekrainer',
    name: 'Käsekrainer',
    unitPriceCents: 450,
    quantity: 2,
    extras: [{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }],
    note: 'Scharf',
    vatRate: 10,
    ...overrides,
  }
}

function makeDraft(lines: SaleLine[] = [makeLine()]): OrderDraft {
  return { lines, note: 'Tisch 2', discountCents: 0 }
}

function makeParked(id: string, name: string, lines: SaleLine[] = [makeLine()]): ParkedOrder {
  return { id, name, lines, note: 'Abholung', discountCents: 0 }
}

it('parkt eine benannte Bestellung und zeigt mehrere gespeicherte Bestellungen', async () => {
  const orders = [
    makeParked('p-1', 'Tisch 3'),
    makeParked('p-2', 'Abholung Müller', [makeLine({ lineId: 'a-1', productId: 'ayran', name: 'Ayran', unitPriceCents: 250, quantity: 1, extras: [], note: '', vatRate: 20 })]),
  ]
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders },
  })

  expect(wrapper.get('[role="dialog"]').attributes('aria-modal')).toBe('true')
  const input = wrapper.get('#parked-order-name')
  await wrapper.get('.park-form').trigger('submit')
  expect(wrapper.get('[role="alert"]').text()).toContain('Namen')

  await input.setValue('  Tisch 5  ')
  await wrapper.get('.park-form').trigger('submit')
  expect(wrapper.emitted('park')).toEqual([['Tisch 5']])

  const items = wrapper.findAll('.parked-order')
  expect(items).toHaveLength(2)
  expect(items[0].text()).toContain('Tisch 3')
  expect(items[0].text()).toContain('2 Artikel')
  expect(normalize(items[0].text())).toContain('€ 11,00')
  expect(items[0].text()).toContain('Extra Käse')
  expect(items[0].text()).toContain('Notiz: Scharf')
  expect(items[1].text()).toContain('Abholung Müller')
  expect(items[1].text()).toContain('1 Artikel')
})

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

it('nimmt eine geparkte Bestellung bei leerer Kasse direkt wieder auf', async () => {
  const parked = makeParked('p-1', 'Tisch 3')
  const wrapper = mount(ParkedOrders, {
    props: { draft: { lines: [], note: '', discountCents: 0 }, orders: [parked] },
  })

  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.text()).toContain('Keine offene Bestellung')
  await wrapper.get('.resume-button').trigger('click')
  expect(wrapper.emitted('resume')).toEqual([[parked]])
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)
})

it('überschreibt eine offene Bestellung nicht still und verlangt eine Bestätigung', async () => {
  const parked = makeParked('p-1', 'Tisch 3')
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [parked] },
  })

  await wrapper.get('.resume-button').trigger('click')
  expect(wrapper.emitted('resume')).toBeUndefined()
  const conflict = wrapper.get('[role="alertdialog"]')
  expect(conflict.text()).toContain('Tisch 3')
  expect(conflict.text()).toContain('verworfen')
  expect(conflict.text()).toContain('nicht gespeichert')

  await wrapper.get('.secondary-button').trigger('click')
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)
  expect(wrapper.emitted('resume')).toBeUndefined()

  await wrapper.get('.resume-button').trigger('click')
  await wrapper.get('.danger-button').trigger('click')
  expect(wrapper.emitted('resume')).toEqual([[parked]])
})

it('meldet Fehler, Busy-Zustand und Schließen', async () => {
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [], busy: true, error: 'Speicher voll.' },
  })

  expect(wrapper.get('.primary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.secondary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('[role="alert"]').text()).toContain('Speicher voll.')
  expect(wrapper.text()).toContain('Noch keine Bestellungen geparkt')
  await wrapper.get('.secondary-button').trigger('click')
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.setProps({ busy: false })
  await wrapper.get('.secondary-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toHaveLength(2)
})

it.each([
  ['Nullbreite-Leerzeichen', '​'],
  ['BOM', '﻿'],
  ['ZWJ', '‍'],
  ['geschützte Leerzeichen', '  '],
  ['Steuerzeichen', '\u0007\u0000'],
  ['kombinierendes Zeichen', '́'],
  ['Mischung', ' ​ ﻿ '],
])('lehnt unsichtbare Parknamen ab: %s', async (_label, value) => {
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [] },
  })
  await wrapper.get('#parked-order-name').setValue(value)
  await wrapper.get('.park-form').trigger('submit')
  expect(wrapper.emitted('park')).toBeUndefined()
  expect(wrapper.get('[role="alert"]').text()).toContain('sichtbaren Namen')
})

it('erhält normale deutsche Parknamen unverändert', async () => {
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [] },
  })
  await wrapper.get('#parked-order-name').setValue(' Abholung Jörg Müßig ')
  await wrapper.get('.park-form').trigger('submit')
  expect(wrapper.emitted('park')).toEqual([['Abholung Jörg Müßig']])
})

it('löscht eine unbezahlte Parkbestellung erst nach ausdrücklicher Bestätigung mit Name und Betrag', async () => {
  const orders = [makeParked('p-1', 'Tisch 3'), makeParked('p-2', 'Abholung Müller')]
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders },
  })

  await wrapper.get('[aria-label="Bestellung Abholung Müller löschen"]').trigger('click')
  expect(wrapper.emitted('discard')).toBeUndefined()
  const confirm = wrapper.get('.discard-card')
  expect(confirm.attributes('role')).toBe('alertdialog')
  const text = normalize(confirm.text())
  expect(text).toContain('Abholung Müller')
  expect(text).toContain('€ 11,00')
  expect(text).toContain('endgültig gelöscht')
  expect(wrapper.get('.dialog-card').attributes('inert')).toBeDefined()

  await wrapper.get('.confirm-discard-button').trigger('click')
  expect(wrapper.emitted('discard')).toEqual([['p-2']])
  expect(wrapper.get('.confirm-discard-button').attributes('disabled')).toBeDefined()
  await wrapper.get('.confirm-discard-button').trigger('click')
  expect(wrapper.emitted('discard')).toHaveLength(1)

  await wrapper.setProps({ busy: true })
  expect(wrapper.get('.confirm-discard-button').text()).toContain('Wird gelöscht')
  expect(wrapper.get('.cancel-discard').attributes('disabled')).toBeDefined()
  await wrapper.setProps({ busy: false, orders: [orders[0]] })
  expect(wrapper.find('.discard-card').exists()).toBe(false)
  expect(wrapper.findAll('.parked-order')).toHaveLength(1)
  expect(wrapper.emitted('resume')).toBeUndefined()
})

it('bricht das Löschen ohne Datenänderung ab und erlaubt nach Fehler einen neuen Versuch', async () => {
  const orders = [makeParked('p-1', 'Tisch 3')]
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders },
  })

  await wrapper.get('.discard-button').trigger('click')
  await wrapper.get('.cancel-discard').trigger('click')
  expect(wrapper.find('.discard-card').exists()).toBe(false)
  expect(wrapper.emitted('discard')).toBeUndefined()
  expect(wrapper.findAll('.parked-order')).toHaveLength(1)

  await wrapper.get('.discard-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await wrapper.vm.$nextTick()
  expect(wrapper.find('.discard-card').exists()).toBe(false)
  expect(wrapper.emitted('discard')).toBeUndefined()
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.get('.discard-button').trigger('click')
  await wrapper.get('.confirm-discard-button').trigger('click')
  await wrapper.setProps({ busy: true })
  await wrapper.setProps({ busy: false, error: 'Löschen fehlgeschlagen.' })
  expect(wrapper.get('.discard-card [role="alert"]').text()).toContain('Löschen fehlgeschlagen.')
  expect(wrapper.get('.confirm-discard-button').attributes('disabled')).toBeUndefined()
  await wrapper.get('.confirm-discard-button').trigger('click')
  expect(wrapper.emitted('discard')).toEqual([['p-1'], ['p-1']])
})

it('sperrt Löschen während einer laufenden Speicherung', async () => {
  const wrapper = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [makeParked('p-1', 'Tisch 3')], busy: true },
  })
  expect(wrapper.get('.discard-button').attributes('disabled')).toBeDefined()
  await wrapper.get('.discard-button').trigger('click')
  expect(wrapper.find('.discard-card').exists()).toBe(false)
})

it('unterscheidet beim Wechsel zwischen unveränderter und geänderter geöffneter Parkbestellung', async () => {
  const other = makeParked('p-2', 'Tisch 5')
  const saved = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [other], currentId: 'p-1', currentName: 'Tisch 3', modified: false },
  })
  await saved.get('.resume-button').trigger('click')
  expect(saved.get('[role="alertdialog"]').text()).toContain('wird „Tisch 3“ geschlossen')
  expect(saved.get('[role="alertdialog"]').text()).toContain('unverändert gespeichert')

  const changed = mount(ParkedOrders, {
    props: { draft: makeDraft(), orders: [other], currentId: 'p-1', currentName: 'Tisch 3', modified: true },
  })
  await changed.get('.resume-button').trigger('click')
  expect(changed.get('[role="alertdialog"]').text()).toContain('Änderungen sind nicht gespeichert')
  expect(changed.emitted('resume')).toBeUndefined()
})
