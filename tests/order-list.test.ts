// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import OrderList from '../app/components/register/OrderList.vue'
import type { SaleLine } from '../app/domain/register'

enableAutoUnmount(afterEach)

type Box = { top: number, bottom: number }

const listBox: Box = { top: 0, bottom: 200 }
const itemBoxes = new Map<string, Box>()

function makeRect(box: Box): DOMRect {
  return {
    top: box.top,
    bottom: box.bottom,
    left: 0,
    right: 300,
    width: 300,
    height: box.bottom - box.top,
    x: 0,
    y: box.top,
    toJSON: () => ({}),
  } as DOMRect
}

function installLayoutMock(): void {
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (
    this: HTMLElement,
  ) {
    if (this.classList.contains('order-lines')) return makeRect(listBox)
    const key = this.dataset.lineId ?? this.dataset.productId
    const box = key ? itemBoxes.get(key) : undefined
    return makeRect(box ?? { top: 0, bottom: 0 })
  })
}

function makeLines(count: number): SaleLine[] {
  return Array.from({ length: count }, (_, index) => ({
    lineId: `produkt-${index + 1}`,
    productId: `produkt-${index + 1}`,
    name: `Produkt ${index + 1}`,
    unitPriceCents: 100 + index * 10,
    quantity: 1,
    extras: [],
    note: '',
    vatRate: 10,
  }))
}

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

afterEach(() => {
  itemBoxes.clear()
  vi.restoreAllMocks()
})

it('scrollt eine außerhalb liegende bestehende Position bei Mengenänderung sichtbar', async () => {
  installLayoutMock()
  const lines = makeLines(6)
  itemBoxes.set('produkt-1', { top: -300, bottom: -240 })
  const wrapper = mount(OrderList, { props: { lines } })
  const listElement = wrapper.get('.order-lines').element as HTMLElement
  listElement.scrollTop = 300

  await wrapper.setProps({
    lines: lines.map((line, index) => (index === 0 ? { ...line, quantity: 2 } : line)),
  })
  await flushPromises()

  expect(listElement.scrollTop).toBe(0)
})

it('scrollt eine neu hinzugefügte Position am unteren Rand in den sichtbaren Bereich', async () => {
  installLayoutMock()
  const lines = makeLines(4)
  itemBoxes.set('produkt-5', { top: 230, bottom: 290 })
  const wrapper = mount(OrderList, { props: { lines } })
  const listElement = wrapper.get('.order-lines').element as HTMLElement
  listElement.scrollTop = 0

  await wrapper.setProps({
    lines: [
      ...lines,
      {
        lineId: 'produkt-5',
        productId: 'produkt-5',
        name: 'Produkt 5',
        unitPriceCents: 140,
        quantity: 1,
        extras: [],
        note: '',
        vatRate: 10,
      },
    ],
  })
  await flushPromises()

  expect(listElement.scrollTop).toBe(90)
})

it('scrollt nicht, wenn eine geänderte Position bereits vollständig sichtbar ist', async () => {
  installLayoutMock()
  const lines = makeLines(3)
  itemBoxes.set('produkt-2', { top: 40, bottom: 100 })
  const wrapper = mount(OrderList, { props: { lines } })
  const listElement = wrapper.get('.order-lines').element as HTMLElement
  listElement.scrollTop = 35

  await wrapper.setProps({
    lines: lines.map((line, index) => (index === 1 ? { ...line, quantity: 3 } : line)),
  })
  await flushPromises()

  expect(listElement.scrollTop).toBe(35)
})

it('scrollt beim Entfernen einer Position nicht', async () => {
  installLayoutMock()
  const lines = makeLines(3)
  itemBoxes.set('produkt-1', { top: -120, bottom: -60 })
  itemBoxes.set('produkt-3', { top: 30, bottom: 90 })
  const wrapper = mount(OrderList, { props: { lines } })
  const listElement = wrapper.get('.order-lines').element as HTMLElement
  listElement.scrollTop = 60

  await wrapper.setProps({ lines: [lines[0], lines[2]] })
  await flushPromises()

  expect(listElement.scrollTop).toBe(60)
  expect(wrapper.findAll('.order-line')).toHaveLength(2)
})

it('meldet Mengenänderungen, Bearbeiten und Entfernen über die Schaltflächen mit lineId', async () => {
  const lines = makeLines(1)
  lines[0].quantity = 2
  const wrapper = mount(OrderList, { props: { lines } })

  await wrapper.get('[aria-label="Menge von Produkt 1 erhöhen"]').trigger('click')
  await wrapper.get('[aria-label="Menge von Produkt 1 verringern"]').trigger('click')
  await wrapper.get('[aria-label="Produkt 1 bearbeiten"]').trigger('click')
  await wrapper.get('[aria-label="Produkt 1 entfernen"]').trigger('click')

  expect(wrapper.emitted('increment')).toEqual([['produkt-1']])
  expect(wrapper.emitted('decrement')).toEqual([['produkt-1']])
  expect(wrapper.emitted('edit')).toEqual([['produkt-1']])
  expect(wrapper.emitted('remove')).toEqual([['produkt-1']])
})

it('zeigt Varianten desselben Artikels getrennt mit Extras, Notiz und korrektem Positionspreis', async () => {
  const lines: SaleLine[] = [
    {
      lineId: 'k-plain',
      productId: 'kaesekrainer',
      name: 'Käsekrainer',
      unitPriceCents: 450,
      quantity: 1,
      extras: [],
      note: '',
      vatRate: 10,
    },
    {
      lineId: 'k-extra',
      productId: 'kaesekrainer',
      name: 'Käsekrainer',
      unitPriceCents: 450,
      quantity: 2,
      extras: [
        { id: 'extra-kase', name: 'Extra Käse', priceCents: 100 },
        { id: 'scharf', name: 'Scharf', priceCents: 0 },
      ],
      note: 'Ohne Zwiebel',
      vatRate: 10,
    },
  ]
  const wrapper = mount(OrderList, { props: { lines } })
  const rows = wrapper.findAll('.order-line')

  expect(rows).toHaveLength(2)
  expect(rows[0].attributes('data-line-id')).toBe('k-plain')
  expect(rows[1].attributes('data-line-id')).toBe('k-extra')
  expect(rows[0].attributes('data-product-id')).toBe('kaesekrainer')
  expect(rows[1].attributes('data-product-id')).toBe('kaesekrainer')

  const plainText = normalize(rows[0].text())
  expect(plainText).toContain('Käsekrainer')
  expect(plainText).toContain('€ 4,50')
  expect(plainText).not.toContain('Notiz:')

  const variantText = normalize(rows[1].text())
  expect(variantText).toContain('Extra Käse')
  expect(variantText).toContain('€ 1,00')
  expect(variantText).toContain('Scharf')
  expect(variantText).toContain('kostenlos')
  expect(variantText).toContain('Notiz: Ohne Zwiebel')
  expect(variantText).toContain('à € 5,50')
  // (450 + 100 + 0) * 2 = 1100 Cent.
  expect(variantText).toContain('€ 11,00')

  const variantRow = wrapper.get('[data-line-id="k-extra"]')
  const variantButtons = variantRow.findAll('.qty-controls button')
  await variantButtons[1].trigger('click')
  await wrapper.get('[data-line-id="k-plain"] .edit-button').trigger('click')
  await variantRow.get('.remove-button').trigger('click')

  expect(wrapper.emitted('increment')).toEqual([['k-extra']])
  expect(wrapper.emitted('edit')).toEqual([['k-plain']])
  expect(wrapper.emitted('remove')).toEqual([['k-extra']])
})

it('scrollt geänderte Varianten anhand der lineId sichtbar', async () => {
  installLayoutMock()
  const lines: SaleLine[] = [
    {
      lineId: 'v-1',
      productId: 'kaesekrainer',
      name: 'Käsekrainer',
      unitPriceCents: 450,
      quantity: 1,
      extras: [],
      note: '',
      vatRate: 10,
    },
    {
      lineId: 'v-2',
      productId: 'kaesekrainer',
      name: 'Käsekrainer',
      unitPriceCents: 450,
      quantity: 1,
      extras: [{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }],
      note: 'Scharf',
      vatRate: 10,
    },
  ]
  itemBoxes.set('v-2', { top: 230, bottom: 290 })
  const wrapper = mount(OrderList, { props: { lines } })
  const listElement = wrapper.get('.order-lines').element as HTMLElement
  listElement.scrollTop = 0

  await wrapper.setProps({
    lines: lines.map(line => line.lineId === 'v-2' ? { ...line, quantity: 2 } : line),
  })
  await flushPromises()

  expect(listElement.scrollTop).toBe(90)
})

it('zeigt bei gesperrter leerer Kasse keinen widersprüchlichen Tipp-Hinweis', () => {
  const locked = mount(OrderList, { props: { lines: [], disabled: true } })
  expect(locked.text()).toContain('Kasse gesperrt')
  expect(locked.text()).toContain('Neue Bestellung')
  expect(locked.text()).not.toContain('Tippen Sie')
  expect(locked.find('.order-lines').exists()).toBe(false)

  const open = mount(OrderList, { props: { lines: [], disabled: false } })
  expect(open.text()).toContain('Noch keine Artikel')
  expect(open.text()).toContain('Tippen Sie auf einen Artikel')
})

it('deaktiviert Bearbeiten und Entfernen bei gesperrter Kasse', async () => {
  const wrapper = mount(OrderList, { props: { lines: makeLines(1), disabled: true } })

  expect(wrapper.get('.edit-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.remove-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('[aria-label="Menge von Produkt 1 erhöhen"]').attributes('disabled'))
    .toBeDefined()
  await wrapper.get('.edit-button').trigger('click')
  expect(wrapper.emitted('edit')).toBeUndefined()
})

it('beschriftet nur bearbeitbare Positionen mit verfügbaren Extras', async () => {
  const wrapper = mount(OrderList, { props: { lines: makeLines(2), extrasIds: new Set(['produkt-1']) } })
  const buttons = wrapper.findAll('.edit-button')
  expect(buttons.map(b => b.text())).toEqual(['Extras', ''])
  await buttons[0]!.trigger('click')
  expect(wrapper.emitted('edit')).toEqual([['produkt-1']])
})
