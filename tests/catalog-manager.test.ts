// @vitest-environment jsdom
import { enableAutoUnmount, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import CatalogManager from '../app/components/catalog/CatalogManager.vue'
import { createDefaultCatalog, validateCatalog, type Catalog } from '../app/domain/catalog'

enableAutoUnmount(afterEach)
beforeEach(() => { vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] }) })
afterEach(() => { vi.useRealTimers() })

/** Lässt den Folgetipp-Schutz nach einer destruktiven Aktion ablaufen. */
async function settle(wrapper: VueWrapper, ms = 800) {
  vi.advanceTimersByTime(ms)
  await wrapper.vm.$nextTick()
}

function selected(wrapper: VueWrapper): string {
  return wrapper.get('.product-row.selected .row-label').text()
}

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

  await settle(wrapper)
  await wrapper.get('.archive-button').trigger('click')
  await wrapper.get('.archive-row').trigger('click')
  expect(wrapper.get('#cm-products-title').text()).toBe('Archivierte Artikel')
  await settle(wrapper)
  await wrapper.get('.restore-button').trigger('click')
  await settle(wrapper)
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

  await settle(wrapper)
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

it('ignoriert einen zweiten Tipp 160 ms nach „Entwurf löschen“ auf dem nachrückenden Artikel', async () => {
  const { wrapper } = setup()
  await button(wrapper, 'Artikel').trigger('click')
  expect(wrapper.get('#cm-editor-title').text()).toBe('Neuer Artikel')

  // Erster Kontakt löscht den Entwurf, danach rückt Leberkäs-Semmel nach.
  await wrapper.get('.discard-draft-button').trigger('click')
  expect(selected(wrapper)).toBe('Leberkäs-Semmel')
  const archive = wrapper.get('.archive-button')
  expect(archive.attributes('disabled')).toBeDefined()

  // Zweiter Kontakt 160 ms später an derselben Stelle.
  vi.advanceTimersByTime(160)
  await archive.trigger('click')
  ;(archive.element as HTMLButtonElement).click()
  await wrapper.vm.$nextTick()
  expect(selected(wrapper)).toBe('Leberkäs-Semmel')
  expect(wrapper.findAll('.product-select').some(row => row.text().includes('Leberkäs-Semmel'))).toBe(true)
  expect(wrapper.get('.archive-row .count').text()).toBe('0')
  expect(wrapper.get('.save-button').attributes('disabled')).toBeDefined()

  // Nach Ablauf des Schutzes ist Archivieren wieder bewusst möglich.
  await settle(wrapper, 700)
  expect(wrapper.get('.archive-button').attributes('disabled')).toBeUndefined()
  await wrapper.get('.archive-button').trigger('click')
  expect(wrapper.get('.archive-row .count').text()).toBe('1')
})

it('schützt auch Archivieren, Wiederherstellen und Extra-Entfernen vor Folgetipps', async () => {
  const { wrapper } = setup()
  await wrapper.vm.$nextTick()
  await wrapper.get('.archive-button').trigger('click')
  expect(selected(wrapper)).toBe('Bosna')
  vi.advanceTimersByTime(160)
  ;(wrapper.get('.archive-button').element as HTMLButtonElement).click()
  await wrapper.vm.$nextTick()
  expect(selected(wrapper)).toBe('Bosna')
  expect(wrapper.get('.archive-row .count').text()).toBe('1')

  await settle(wrapper)
  await wrapper.get('[aria-label="Extra 1 entfernen"]').trigger('click')
  vi.advanceTimersByTime(160)
  ;(wrapper.get('[aria-label="Extra 1 entfernen"]').element as HTMLButtonElement).click()
  await wrapper.vm.$nextTick()
  expect(wrapper.findAll('.extra-name-input').map(input => (input.element as HTMLInputElement).value))
    .toEqual(['Röstzwiebeln', 'Scharf'])

  await settle(wrapper)
  await wrapper.get('.archive-row').trigger('click')
  await wrapper.get('.restore-button').trigger('click')
  expect(wrapper.get('.archive-row .count').text()).toBe('0')
})

it('zeigt bei archivierten Artikeln keinen widersprüchlichen Sichtbarkeitsschalter', async () => {
  const { wrapper } = setup()
  await wrapper.vm.$nextTick()
  expect(wrapper.find('[role="switch"]').exists()).toBe(true)
  await wrapper.get('.archive-button').trigger('click')
  await wrapper.get('.archive-row').trigger('click')
  expect(wrapper.find('[role="switch"]').exists()).toBe(false)
  expect(wrapper.get('.archived-notice').text()).toContain('erscheint nicht in der Kasse')
  expect(wrapper.get('.archived-notice').text()).toContain('Nach dem Wiederherstellen ist der Artikel wieder sichtbar')
})

it('warnt vor dem Bearbeiten von Artikeln der offenen Bestellung und sperrt deren Konditionen', async () => {
  const { wrapper } = setup(undefined, { blockedProductIds: ['kaesekrainer'] })
  await wrapper.vm.$nextTick()
  const notice = wrapper.get('.blocked-notice')
  expect(notice.text()).toContain('Steht in der offenen Bestellung.')
  expect(notice.text()).toContain('bis Sie die Bestellung parken oder kassieren')
  expect(wrapper.get('#cm-name').attributes('disabled')).toBeDefined()
  expect(wrapper.get('#cm-price').attributes('disabled')).toBeDefined()
  expect(wrapper.findAll('[aria-labelledby="cm-vat"] button').every(b => b.attributes('disabled') !== undefined)).toBe(true)
  expect(wrapper.get('.add-extra').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.archive-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.product-row.selected').text()).toContain('in offener Bestellung')

  // Darstellung bleibt änderbar.
  await wrapper.get('#cm-button-label').setValue('Krainer')
  expect(wrapper.get('#cm-button-label').attributes('disabled')).toBeUndefined()

  // Andere Artikel sind frei bearbeitbar.
  await wrapper.findAll('.product-select').find(row => row.text().includes('Bosna'))!.trigger('click')
  expect(wrapper.find('.blocked-notice').exists()).toBe(false)
  expect(wrapper.get('#cm-price').attributes('disabled')).toBeUndefined()
})
