// @vitest-environment jsdom
import { mount } from '@vue/test-utils'
import { expect, it } from 'vitest'
import { createDefaultCatalog, splitPrice, validateCatalog, type Bundle } from '../app/domain/catalog'
import { addBundle, calculateOrderSummary, createOrderDraft, createParkedOrder, incrementLine, removeLine } from '../app/domain/register'
import OpenPrice from '../app/components/register/OpenPrice.vue'
import OffersEditor from '../app/components/catalog/OffersEditor.vue'

it('teilt Restcent stabil auf, erhält die USt und ändert nur eine Aktionsgruppe', () => {
  expect(splitPrice(100, [1, 1, 1])).toEqual([34, 33, 33])
  const catalog = createDefaultCatalog()
  const b: Bundle = {
    id: 'aktion', name: 'Menü', buttonArt: 'auto', buttonColor: 'auto', buttonLabel: '', priceCents: 500,
    categoryId: catalog.categories[0]!.id, visible: true, archived: false,
    items: ['kaesekrainer', 'radler'].map(id => {
      const { name, productId, vatRate } = catalog.products.find(p => p.productId === id)!
      return { name, productId, vatRate, priceCents: 250 }
    }),
  }
  expect(validateCatalog({ ...catalog, bundles: [b] })).toEqual([])
  expect(validateCatalog({ ...catalog, bundles: [{ ...b, priceCents: 499 }] })).not.toEqual([])
  const lines = addBundle(addBundle([], b), b)
  const draft = createOrderDraft(incrementLine(lines, lines[1]!.lineId))
  expect(draft.lines.map(l => l.quantity)).toEqual([2, 2, 1, 1])
  expect(calculateOrderSummary(draft).vatGroups).toHaveLength(2)
  const saved = createParkedOrder(draft, 'park', 'Test')
  expect(removeLine(saved.lines, lines[0]!.lineId)).toEqual(lines.slice(2))
})

it('erfasst Text und Preis bei unveränderter Steuer', async () => {
  const product = { ...createDefaultCatalog().products[0]!, extras: [], openPrice: true }
  const screen = mount(OpenPrice, { props: { product } })
  await screen.findAll('input')[0]!.setValue('Suppe')
  await screen.findAll('input')[1]!.setValue('2,15')
  await screen.get('form').trigger('submit')
  expect(screen.emitted('confirm')?.[0]?.[0]).toMatchObject({ name: 'Suppe', unitPriceCents: 215, vatRate: product.vatRate })
  screen.unmount()
})

it('prüft Cent je Komponente und die UTF-8-Länge der Tastenbeschriftung', async () => {
  const view = mount(OffersEditor, { props: { catalog: createDefaultCatalog() } })
  try {
    await view.get('nav button').trigger('click')
    const [name, label, price] = view.findAll('.fields input')
    await name!.setValue('Mittagsmenü')
    await price!.setValue('0,01')
    const [add, split] = view.findAll('.fields button')
    for (const id of ['bosna', 'cola']) {
      await view.get('[aria-label="Komponente"]').setValue(id)
      await add!.trigger('click')
    }
    expect(split!.attributes('disabled')).toBeDefined()
    expect(view.get('[role=alert]').text()).toContain('0,02')
    await price!.setValue('0,02')
    expect(split!.attributes('disabled')).toBeUndefined()
    await split!.trigger('click')
    expect(view.find('[role=alert]').exists()).toBe(false)
    await label!.setValue('Ä'.repeat(101))
    expect(label!.attributes('aria-invalid')).toBe('true')
    expect(view.get('[role=alert]').text()).toContain('200 Byte')
    expect(view.get('.ui-primary').attributes('disabled')).toBeDefined()
    await label!.setValue('Ä'.repeat(100))
    expect(label!.attributes('aria-invalid')).toBe('false')
    expect(view.get('.ui-primary').attributes('disabled')).toBeUndefined()
  } finally {
    view.unmount()
  }
})
