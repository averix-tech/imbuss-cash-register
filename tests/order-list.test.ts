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
    const box = this.dataset.productId ? itemBoxes.get(this.dataset.productId) : undefined
    return makeRect(box ?? { top: 0, bottom: 0 })
  })
}

function makeLines(count: number): SaleLine[] {
  return Array.from({ length: count }, (_, index) => ({
    productId: `produkt-${index + 1}`,
    name: `Produkt ${index + 1}`,
    unitPriceCents: 100 + index * 10,
    quantity: 1,
  }))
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
      { productId: 'produkt-5', name: 'Produkt 5', unitPriceCents: 140, quantity: 1 },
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

it('meldet Mengenänderungen und Entfernen über die Schaltflächen', async () => {
  const lines = makeLines(1)
  lines[0].quantity = 2
  const wrapper = mount(OrderList, { props: { lines } })

  await wrapper.get('[aria-label="Menge von Produkt 1 erhöhen"]').trigger('click')
  await wrapper.get('[aria-label="Menge von Produkt 1 verringern"]').trigger('click')
  await wrapper.get('[aria-label="Produkt 1 entfernen"]').trigger('click')

  expect(wrapper.emitted('increment')).toEqual([['produkt-1']])
  expect(wrapper.emitted('decrement')).toEqual([['produkt-1']])
  expect(wrapper.emitted('remove')).toEqual([['produkt-1']])
})
