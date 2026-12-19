// @vitest-environment jsdom
import { enableAutoUnmount, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, expect, it } from 'vitest'
import CatalogManager from '../app/components/catalog/CatalogManager.vue'
import { createDefaultCatalog, validateCatalog, type Catalog } from '../app/domain/catalog'

enableAutoUnmount(afterEach)

function setup(catalog: Catalog = { ...createDefaultCatalog(), revision: 7 }, extra: Record<string, unknown> = {}) {
  const wrapper = mount(CatalogManager, { props: { catalog, ...extra }, attachTo: document.body })
  return { wrapper, catalog }
}

function button(wrapper: VueWrapper, text: string) {
  const found = wrapper.findAll('button').find(entry => entry.text().trim() === text)
  if (!found) throw new Error(`Button "${text}" fehlt`)
  return found
}

function saved(wrapper: VueWrapper): Catalog {
  const events = wrapper.emitted('save')
  expect(events).toHaveLength(1)
  return events![0]![0] as Catalog
}

it('legt einen neuen Artikel mit Extras, Farbe und Steuersatz an und speichert eine Kopie', async () => {
  const { wrapper, catalog } = setup()
  const before = JSON.stringify(catalog)

  expect(wrapper.get('.save-button').attributes('disabled')).toBeDefined()
  await button(wrapper, 'Artikel').trigger('click')
  expect(wrapper.get('#cm-editor-title').text()).toBe('Neuer Artikel')
  await wrapper.get('#cm-name').setValue('  Kebab Box  ')
  await wrapper.get('#cm-price').setValue('8,9')
  await wrapper.get('#cm-button-label').setValue('Box')
  await wrapper.findAll('[aria-labelledby="cm-vat"] button')[2]!.trigger('click')
  await wrapper.findAll('[aria-labelledby="cm-vat-extras"] button')[1]!.trigger('click')
  await wrapper.findAll('.color-option').find(option => option.text().includes('Violett'))!.trigger('click')

  await wrapper.get('.add-extra').trigger('click')
  await wrapper.get('.extra-name-input').setValue('Extra Fleisch')
  await wrapper.get('[aria-label="Aufpreis von Extra 1"]').setValue('2')
  await wrapper.get('.add-extra').trigger('click')
  await wrapper.findAll('.extra-name-input')[1]!.setValue('Scharf')
  await wrapper.get('[aria-label="Extra 2 nach oben"]').trigger('click')

  expect(wrapper.get('.preview-tile').text()).toContain('Box')
  await wrapper.get('.save-button').trigger('click')

  const result = saved(wrapper)
  expect(result.revision).toBe(7)
  expect(validateCatalog(result)).toEqual([])
  const created = result.products.at(-1)!
  expect(created).toMatchObject({
    name: 'Kebab Box',
    buttonLabel: 'Box',
    unitPriceCents: 890,
    categoryId: 'speisen',
    vatRate: 20,
    vatRateWithExtras: 10,
    buttonColor: 'violet',
    visible: true,
    archived: false,
  })
  expect(created.productId).toMatch(/^artikel-/)
  expect(created.extras.map(extra => [extra.name, extra.priceCents])).toEqual([['Scharf', 0], ['Extra Fleisch', 200]])
  expect(JSON.stringify(catalog)).toBe(before)
})

it('zeigt deutsche Feldfehler und speichert ungültige Artikel nicht', async () => {
  const { wrapper } = setup()
  await button(wrapper, 'Artikel').trigger('click')
  await wrapper.get('#cm-price').setValue('4,5x')
  await wrapper.get('.save-button').trigger('click')

  expect(wrapper.emitted('save')).toBeUndefined()
  expect(wrapper.text()).toContain('Artikelname darf nicht leer sein.')
  expect(wrapper.text()).toContain('Bitte einen Betrag wie 4,50 eingeben.')
  expect(wrapper.get('.status').text()).toContain('2 Felder prüfen')

  await wrapper.get('#cm-price').setValue('0')
  expect(wrapper.text()).toContain('Preis muss größer als 0 € sein.')
  await wrapper.get('#cm-price').setValue('1000000,01')
  expect(wrapper.text()).toContain('Preis darf höchstens 1.000.000,00 € betragen.')
})

it('bearbeitet einen bestehenden Artikel, ohne die ID zu ändern', async () => {
  const { wrapper } = setup()
  await wrapper.findAll('.product-select').find(row => row.text().includes('Bosna'))!.trigger('click')
  await wrapper.get('#cm-name').setValue('Bosna groß')
  await wrapper.get('#cm-price').setValue('5,20')
  await wrapper.get('#cm-price').trigger('blur')
  expect((wrapper.get('#cm-price').element as HTMLInputElement).value).toBe('5,20')
  await wrapper.get('.save-button').trigger('click')
  const bosna = saved(wrapper).products.find(product => product.productId === 'bosna')!
  expect(bosna).toMatchObject({ name: 'Bosna groß', unitPriceCents: 520 })
})

it('archiviert, macht rückgängig und stellt aus dem Archiv wieder her', async () => {
  const { wrapper } = setup()
  await wrapper.findAll('.product-select').find(row => row.text().includes('Bosna'))!.trigger('click')
  await wrapper.get('.archive-button').trigger('click')
  expect(wrapper.findAll('.product-select').some(row => row.text().includes('Bosna'))).toBe(false)
  expect(wrapper.text()).toContain('„Bosna“ archiviert')

  await button(wrapper, 'Rückgängig').trigger('click')
  expect(wrapper.findAll('.product-select').some(row => row.text().includes('Bosna'))).toBe(true)

  await wrapper.get('.archive-button').trigger('click')
  await wrapper.get('.archive-row').trigger('click')
  expect(wrapper.get('#cm-products-title').text()).toBe('Archivierte Artikel')
  await wrapper.get('.restore-button').trigger('click')
  await wrapper.get('.archive-button').trigger('click')
  await wrapper.get('.save-button').trigger('click')
  const bosna = saved(wrapper).products.find(product => product.productId === 'bosna')!
  expect(bosna).toMatchObject({ archived: true, unitPriceCents: 490, name: 'Bosna' })
})

it('blendet Tasten aus und ändert die Reihenfolge innerhalb der Warengruppe', async () => {
  const { wrapper } = setup()
  await wrapper.get('[aria-label="Bosna nach vorne"]').trigger('click')
  await wrapper.get('[aria-label="Pommes ausblenden"]').trigger('click')
  await wrapper.get('.save-button').trigger('click')
  const result = saved(wrapper)
  const food = result.products.filter(product => product.categoryId === 'speisen').map(product => product.productId)
  expect(food.slice(0, 2)).toEqual(['bosna', 'kaesekrainer'])
  expect(result.products.find(product => product.productId === 'pommes')?.visible).toBe(false)
})

it('legt Warengruppen an, benennt sie um, verschiebt sie und löscht nur leere', async () => {
  const { wrapper } = setup()
  await wrapper.get('.add-category').trigger('click')
  await wrapper.get('#cm-category-label').setValue('Getränke')
  await wrapper.get('.save-button').trigger('click')
  expect(wrapper.emitted('save')).toBeUndefined()
  expect(wrapper.text()).toContain('Warengruppe „Getränke“ gibt es bereits.')

  await wrapper.get('#cm-category-label').setValue('Vom Grill')
  await wrapper.get('[aria-label="Warengruppe nach oben"]').trigger('click')
  await button(wrapper, 'Artikel').trigger('click')
  await wrapper.get('#cm-name').setValue('Cevapcici')
  await wrapper.get('#cm-price').setValue('9,50')
  expect(wrapper.get('[aria-label="Leere Warengruppe löschen"]').attributes('disabled')).toBeDefined()

  await wrapper.get('.save-button').trigger('click')
  const result = saved(wrapper)
  expect(result.categories.map(category => category.label)).toEqual(['Speisen', 'Getränke', 'Vom Grill', 'Snacks & Süßes'])
  const grill = result.categories[2]!
  expect(result.products.at(-1)).toMatchObject({ name: 'Cevapcici', categoryId: grill.id, vatRate: 20 })
})

it('löscht leere Warengruppen und verwirft neue Entwürfe', async () => {
  const { wrapper } = setup()
  await wrapper.get('.add-category').trigger('click')
  expect(wrapper.findAll('.category-row')).toHaveLength(5)
  await wrapper.get('[aria-label="Leere Warengruppe löschen"]').trigger('click')
  expect(wrapper.findAll('.category-row')).toHaveLength(4)

  await button(wrapper, 'Artikel').trigger('click')
  await button(wrapper, 'Entwurf löschen').trigger('click')
  expect(wrapper.get('.save-button').attributes('disabled')).toBeDefined()
})

it('schützt ungespeicherte Änderungen vor versehentlichem Schließen', async () => {
  const { wrapper } = setup()
  await button(wrapper, 'Schließen').trigger('click')
  expect(wrapper.emitted('cancel')).toHaveLength(1)

  await wrapper.get('#cm-name').setValue('Anders')
  await button(wrapper, 'Schließen').trigger('click')
  expect(wrapper.emitted('cancel')).toHaveLength(1)
  expect(wrapper.get('[role="alertdialog"]').text()).toContain('Änderungen verwerfen?')
  await button(wrapper, 'Weiter bearbeiten').trigger('click')
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)

  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await wrapper.vm.$nextTick()
  await button(wrapper, 'Verwerfen').trigger('click')
  expect(wrapper.emitted('cancel')).toHaveLength(2)
})

it('sperrt die Bearbeitung beim Speichern und zeigt Speicherfehler', async () => {
  const { wrapper } = setup(undefined, { busy: true, error: 'Sortiment konnte nicht gespeichert werden.' })
  expect(wrapper.get('[role="alert"]').text()).toBe('Sortiment konnte nicht gespeichert werden.')
  expect(wrapper.get('fieldset').attributes('disabled')).toBeDefined()
  await button(wrapper, 'Schließen').trigger('click')
  expect(wrapper.emitted('cancel')).toBeUndefined()
})

it('übernimmt einen neuen Katalog, solange nichts geändert wurde', async () => {
  const { wrapper } = setup()
  const next = { ...createDefaultCatalog(), revision: 8 }
  next.products[0]!.name = 'Käsekrainer XL'
  await wrapper.setProps({ catalog: next })
  expect(wrapper.text()).toContain('Käsekrainer XL')
})
