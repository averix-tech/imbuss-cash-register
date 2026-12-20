// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it } from 'vitest'
import ProductGrid from '../app/components/register/ProductGrid.vue'
import { createDefaultCatalog, PRODUCT_CATEGORIES, PRODUCTS, type CatalogProduct } from '../app/domain/catalog'

enableAutoUnmount(afterEach)

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

it('zeigt das Demosortiment in drei Warengruppen und meldet die Auswahl', async () => {
  const wrapper = mount(ProductGrid, { props: { products: PRODUCTS, categories: PRODUCT_CATEGORIES } })
  expect(wrapper.findAll('section h2').map(h => h.text())).toEqual(['Speisen', 'Getränke', 'Snacks & Süßes'])
  expect(wrapper.findAll('.product-button')).toHaveLength(15)
  expect(wrapper.get('.product-grid').attributes('style')).toContain('grid-template-rows')

  await wrapper.get('[aria-label^="Bosna hinzufügen"]').trigger('click')
  expect(wrapper.emitted('select')?.[0]?.[0]).toMatchObject({ productId: 'bosna' })
})

it('nutzt Reihenfolge, Beschriftung, Farbe und Sichtbarkeit aus dem Katalog', () => {
  const catalog = createDefaultCatalog()
  catalog.categories = [{ id: 'grill', label: 'Vom Grill' }, ...catalog.categories]
  const kebab: CatalogProduct = {
    ...catalog.products[0]!,
    productId: 'artikel-kebab',
    name: 'Kebab Box mit Pepsi',
    buttonLabel: 'Kebab Box',
    buttonColor: 'violet',
    categoryId: 'grill',
    unitPriceCents: 890,
  }
  const products = catalog.products.map(product =>
    product.productId === 'bosna' ? { ...product, visible: false }
      : product.productId === 'pommes' ? { ...product, archived: true }
        : product,
  )
  const wrapper = mount(ProductGrid, { props: { products: [kebab, ...products], categories: catalog.categories } })

  const headings = wrapper.findAll('section h2').map(h => h.text())
  expect(headings[0]).toBe('Vom Grill')
  const first = wrapper.get('.product-button')
  expect(normalize(first.text())).toContain('Kebab Box')
  expect(first.text()).not.toContain('Pepsi')
  expect(first.attributes('style')).toContain('--tile: #ece7ff')
  expect(wrapper.text()).not.toContain('Bosna')
  expect(wrapper.text()).not.toContain('Pommes')
  expect(wrapper.findAll('.product-button')).toHaveLength(14)
})

it('lässt Gruppen ohne sichtbare Artikel weg und zeigt sonst einen leeren Zustand', () => {
  const hidden = createDefaultCatalog().products.map(product => ({ ...product, visible: false }))
  const wrapper = mount(ProductGrid, { props: { products: hidden, categories: PRODUCT_CATEGORIES } })
  expect(wrapper.find('.product-button').exists()).toBe(false)
  expect(wrapper.get('[role="status"]').text()).toContain('Keine Artikel in der Kasse')
})

it('sperrt alle Tasten während laufender Aktionen', () => {
  const wrapper = mount(ProductGrid, { props: { products: PRODUCTS, categories: PRODUCT_CATEGORIES, disabled: true } })
  expect(wrapper.findAll('.product-button').every(button => button.attributes('disabled') !== undefined)).toBe(true)
})

it('kürzt lange Warengruppennamen nur in der Überschrift und behält alle Tasten', () => {
  const catalog = createDefaultCatalog()
  const longLabel = 'Sehr lange Warengruppe '.repeat(7).trim().slice(0, 153)
  expect(longLabel).toHaveLength(153)
  catalog.categories[0] = { ...catalog.categories[0]!, label: longLabel }
  const wrapper = mount(ProductGrid, { props: { products: catalog.products, categories: catalog.categories } })
  const label = wrapper.get('.category-label')
  expect(label.text()).toBe(longLabel)
  expect(label.attributes('title')).toBe(longLabel)
  expect(wrapper.findAll('.category-group')[0]!.findAll('.product-button')).toHaveLength(6)
})

it('zeigt manuell gewählte Symbole auf der Kassentaste, sonst die automatische Zuordnung', () => {
  const catalog = createDefaultCatalog()
  const products = catalog.products.map(product =>
    product.productId === 'bosna' ? { ...product, name: 'Bosna scharf', buttonArt: 'kaffee' as const }
      : product.productId === 'pommes' ? { ...product, buttonArt: 'auto' as const }
        : product,
  )
  const legacy = { ...products.find(product => product.productId === 'ayran')! } as Partial<CatalogProduct>
  delete legacy.buttonArt
  const wrapper = mount(ProductGrid, {
    props: { products: products.map(product => product.productId === 'ayran' ? legacy as CatalogProduct : product), categories: catalog.categories },
  })
  const art = (label: string) => wrapper.get(`[aria-label^="${label} hinzufügen"] svg[data-art]`).attributes('data-art')
  expect(art('Bosna scharf')).toBe('kaffee')
  expect(art('Pommes')).toBe('pommes')
  expect(art('Ayran')).toBe('ayran')
  expect(art('Käsekrainer')).toBe('kaesekrainer')
})
