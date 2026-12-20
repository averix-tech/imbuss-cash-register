import { describe, expect, it } from 'vitest'
import {
  buttonLabelOf,
  CatalogValidationError,
  cloneCatalog,
  createDefaultCatalog,
  createUniqueId,
  issueKey,
  MAX_EXTRAS_PER_PRODUCT,
  MAX_PRICE_CENTS,
  moveItem,
  moveProductWithinCategory,
  normalizeCatalog,
  PRODUCT_CATEGORIES,
  PRODUCTS,
  sellableProducts,
  toProduct,
  validateCatalog,
  vatRateFor,
  type Catalog,
  type CatalogProduct,
} from '../app/domain/catalog'
import { addProduct, calculateTotalCents } from '../app/domain/register'
import { ART_LABELS, resolveArtKey, resolveButtonArt, monogramOf } from '../app/components/catalog/productArt'
import { BUTTON_ART_KEYS, buttonArtOf, isButtonArt } from '../app/domain/catalog'
import { categoryTone, resolveTone } from '../app/components/catalog/palette'

function makeProduct(overrides: Partial<CatalogProduct> = {}): CatalogProduct {
  return {
    productId: 'artikel-test',
    name: 'Kebab Box',
    unitPriceCents: 890,
    categoryId: 'speisen',
    vatRate: 10,
    vatRateWithExtras: 10,
    extras: [{ id: 'extra-1', name: 'Extra Fleisch', priceCents: 200 }],
    buttonLabel: '',
    buttonColor: 'auto',
    buttonArt: 'auto',
    visible: true,
    archived: false,
    ...overrides,
  }
}

function catalogWith(...products: CatalogProduct[]): Catalog {
  return { revision: 3, categories: PRODUCT_CATEGORIES.map(category => ({ ...category })), products }
}

function keys(catalog: Catalog): string[] {
  return validateCatalog(catalog).map(issue => issue.key)
}

describe('Startsortiment', () => {
  it('behält die Demoexporte und ergänzt den Steuersatz mit Extras', () => {
    expect(PRODUCTS).toHaveLength(15)
    expect(PRODUCT_CATEGORIES.map(category => category.id)).toEqual(['speisen', 'getraenke', 'snacks'])
    expect(PRODUCTS.find(product => product.productId === 'kornspitz')?.vatRateWithExtras).toBe(10)
    for (const product of PRODUCTS.filter(entry => entry.productId !== 'kornspitz')) {
      expect(product.vatRateWithExtras).toBe(product.vatRate)
    }
  })

  it('erzeugt einen gültigen, unabhängigen Standardkatalog', () => {
    const catalog = createDefaultCatalog()
    expect(catalog.revision).toBe(0)
    expect(validateCatalog(catalog)).toEqual([])
    expect(catalog.products.every(product => product.visible && !product.archived && product.buttonColor === 'auto')).toBe(true)
    catalog.products[0]!.extras[0]!.priceCents = 999
    expect(PRODUCTS[0]!.extras[0]!.priceCents).toBe(100)
  })
})

describe('validateCatalog', () => {
  it('akzeptiert einen neuen Artikel in einer neuen Warengruppe', () => {
    const catalog = catalogWith(makeProduct({ categoryId: 'grill' }))
    catalog.categories.push({ id: 'grill', label: 'Grill' })
    expect(validateCatalog(catalog)).toEqual([])
  })

  it('meldet Preisfehler verständlich auf Deutsch', () => {
    const issues = validateCatalog(catalogWith(
      makeProduct({ productId: 'a', unitPriceCents: 0 }),
      makeProduct({ productId: 'b', unitPriceCents: MAX_PRICE_CENTS + 1 }),
      makeProduct({ productId: 'c', unitPriceCents: 4.5 }),
      makeProduct({ productId: 'd', extras: [{ id: 'x', name: 'Soße', priceCents: -1 }] }),
    ))
    expect(issues).toEqual(expect.arrayContaining([
      { key: issueKey.product('a', 'price'), message: 'Preis muss größer als 0 € sein.' },
      { key: issueKey.product('b', 'price'), message: 'Preis darf höchstens 1.000.000,00 € betragen.' },
      { key: issueKey.product('c', 'price'), message: 'Preis muss ein Betrag in Euro und Cent sein.' },
      { key: issueKey.extra('d', 'x', 'price'), message: 'Aufpreis darf nicht negativ sein.' },
    ]))
  })

  it('erlaubt kostenlose Extras und den Höchstpreis', () => {
    const product = makeProduct({ unitPriceCents: MAX_PRICE_CENTS, extras: [{ id: 'x', name: 'Scharf', priceCents: 0 }] })
    expect(validateCatalog(catalogWith(product))).toEqual([])
  })

  it('lehnt leere, unsichtbare, zu lange und doppelte Namen ab', () => {
    const issues = validateCatalog(catalogWith(
      makeProduct({ productId: 'a', name: '​ ' }),
      makeProduct({ productId: 'b', name: 'ä'.repeat(101) }),
      makeProduct({ productId: 'c', extras: [{ id: 'x', name: 'Käse', priceCents: 0 }, { id: 'y', name: ' käse ', priceCents: 0 }] }),
    ))
    expect(issues).toEqual(expect.arrayContaining([
      { key: issueKey.product('a', 'name'), message: 'Artikelname darf nicht leer sein.' },
      { key: issueKey.product('b', 'name'), message: 'Artikelname ist zu lang (höchstens 200 Byte).' },
      { key: issueKey.extra('c', 'y', 'name'), message: 'Extra „käse“ gibt es bereits.' },
    ]))
    // 100 Umlaute = 200 Byte sind erlaubt.
    expect(keys(catalogWith(makeProduct({ name: 'ä'.repeat(100) })))).toEqual([])
  })

  it('prüft Warengruppe, Steuersätze, Farbe, Extras-Anzahl und IDs', () => {
    const tooMany = Array.from({ length: MAX_EXTRAS_PER_PRODUCT + 1 }, (_, index) => ({ id: `e${index}`, name: `Extra ${index}`, priceCents: 10 }))
    const catalog = catalogWith(
      makeProduct({ productId: 'a', categoryId: 'unbekannt' }),
      makeProduct({ productId: 'b', vatRate: 13 as never, vatRateWithExtras: 0 as never }),
      makeProduct({ productId: 'c', buttonColor: 'pink' as never }),
      makeProduct({ productId: 'd', extras: tooMany }),
      makeProduct({ productId: 'd' }),
    )
    expect(keys(catalog)).toEqual(expect.arrayContaining([
      issueKey.product('a', 'category'),
      issueKey.product('b', 'vat'),
      issueKey.product('b', 'vatWithExtras'),
      issueKey.product('c', 'buttonColor'),
      issueKey.product('d', 'extras'),
      issueKey.product('d', 'id'),
    ]))
    expect(validateCatalog(catalogWith(makeProduct({ productId: 'd', extras: tooMany.slice(0, 50) })))).toEqual([])
  })

  it('verlangt eindeutige, benannte Warengruppen', () => {
    const catalog = catalogWith()
    catalog.categories.push({ id: 'neu', label: ' speisen ' }, { id: 'leer', label: '  ' }, { id: 'neu', label: 'Grill' })
    expect(validateCatalog(catalog).map(issue => issue.message)).toEqual(expect.arrayContaining([
      'Warengruppe „speisen“ gibt es bereits.',
      'Name der Warengruppe darf nicht leer sein.',
      'Warengruppen-ID ist doppelt vergeben.',
    ]))
  })

  it('lehnt Steuerzeichen in Beschriftungen ab', () => {
    expect(validateCatalog(catalogWith(makeProduct({ buttonLabel: 'Box\u0007' })))[0]?.message)
      .toBe('Tastenbeschriftung darf keine Steuerzeichen enthalten.')
  })
})

describe('normalizeCatalog', () => {
  it('trimmt Texte, behält IDs und wirft bei Fehlern alle Feldfehler', () => {
    const catalog = catalogWith(makeProduct({ name: '  Kebab Box ', buttonLabel: '   ', extras: [{ id: 'x', name: ' Käse ', priceCents: 100 }] }))
    const normalized = normalizeCatalog(catalog)
    expect(normalized.products[0]).toMatchObject({ productId: 'artikel-test', name: 'Kebab Box', buttonLabel: '', extras: [{ id: 'x', name: 'Käse', priceCents: 100 }] })
    expect(catalog.products[0]!.name).toBe('  Kebab Box ')
    expect(normalized.revision).toBe(3)

    try {
      normalizeCatalog(catalogWith(makeProduct({ name: '', unitPriceCents: 0 })))
      expect.unreachable()
    } catch (error) {
      expect(error).toBeInstanceOf(CatalogValidationError)
      expect((error as CatalogValidationError).issues).toHaveLength(2)
    }
  })
})

describe('Hilfsfunktionen', () => {
  it('verwendet bei leerer Tastenbeschriftung den Artikelnamen', () => {
    expect(buttonLabelOf(makeProduct())).toBe('Kebab Box')
    expect(buttonLabelOf(makeProduct({ buttonLabel: ' Box ' }))).toBe('Box')
    expect(buttonLabelOf(PRODUCTS[0]!)).toBe('Käsekrainer')
  })

  it('wählt den Steuersatz mit Extras', () => {
    const bread = PRODUCTS.find(product => product.productId === 'kornspitz')!
    expect(vatRateFor(bread, 0)).toBe(4.9)
    expect(vatRateFor(bread, 1)).toBe(10)
    expect(vatRateFor({ ...bread, vatRateWithExtras: undefined }, 2)).toBe(4.9)
  })

  it('zeigt nur sichtbare, aktive Artikel bekannter Warengruppen', () => {
    const catalog = catalogWith(
      makeProduct({ productId: 'a' }),
      makeProduct({ productId: 'b', visible: false }),
      makeProduct({ productId: 'c', archived: true }),
      makeProduct({ productId: 'd', categoryId: 'weg' }),
    )
    expect(sellableProducts(catalog).map(product => product.productId)).toEqual(['a'])
  })

  it('macht einen neuen Artikel sofort mit Preis und Extras verkaufbar', () => {
    const catalog = normalizeCatalog(catalogWith(makeProduct()))
    const product = toProduct(catalog.products[0]!)
    let lines = addProduct([], product)
    lines = addProduct(lines, product, { extras: [product.extras[0]!] })
    expect(lines.map(line => [line.name, line.unitPriceCents, line.vatRate])).toEqual([['Kebab Box', 890, 10], ['Kebab Box', 890, 10]])
    expect(calculateTotalCents(lines)).toBe(890 + 1090)
  })

  it('erzeugt freie, stabile IDs', () => {
    const tokens = ['a', 'a', 'b']
    expect(createUniqueId('artikel', ['artikel-a'], () => tokens.shift()!)).toBe('artikel-b')
    expect(createUniqueId('extra', [])).toMatch(/^extra-[0-9a-z]{10}$/)
    expect(() => createUniqueId('x', ['x-a'], () => 'a')).toThrow('keine freie ID')
  })

  it('verschiebt Elemente und Artikel nur innerhalb ihrer Warengruppe', () => {
    expect(moveItem([1, 2, 3], 0, 2)).toEqual([2, 3, 1])
    expect(moveItem([1, 2, 3], 0, -1)).toEqual([1, 2, 3])
    const list = [
      makeProduct({ productId: 'a' }),
      makeProduct({ productId: 'drink', categoryId: 'getraenke' }),
      makeProduct({ productId: 'old', archived: true }),
      makeProduct({ productId: 'b' }),
    ]
    expect(moveProductWithinCategory(list, 'b', -1).map(p => p.productId)).toEqual(['b', 'drink', 'old', 'a'])
    expect(moveProductWithinCategory(list, 'a', -1).map(p => p.productId)).toEqual(['a', 'drink', 'old', 'b'])
  })

  it('kopiert Kataloge tief', () => {
    const catalog = catalogWith(makeProduct())
    const copy = cloneCatalog(catalog)
    copy.products[0]!.extras[0]!.name = 'Anders'
    copy.categories[0]!.label = 'Anders'
    expect(catalog.products[0]!.extras[0]!.name).toBe('Extra Fleisch')
    expect(catalog.categories[0]!.label).toBe('Speisen')
  })
})

describe('Darstellung', () => {
  it('findet passende Ersatzillustrationen', () => {
    expect(resolveArtKey('kaesekrainer')).toBe('kaesekrainer')
    expect(resolveArtKey('artikel-1', 'Kebab Box Pepsi')).toBe('duerum')
    expect(resolveArtKey('artikel-2', 'Red Bull 0,25l')).toBe('cola')
    expect(resolveArtKey('artikel-3', 'Melange')).toBe('kaffee')
    expect(resolveArtKey('artikel-4', 'Vegi Dürüm')).toBe('falafel-duerum')
    expect(resolveArtKey('artikel-5', 'Zuckerl')).toBe('monogram')
    expect(monogramOf(' Ötscher')).toBe('Ö')
    // Umbenannte Demoartikel verlieren ihre ursprüngliche Zeichnung.
    expect(resolveArtKey('kaesekrainer', 'Käsekrainer')).toBe('kaesekrainer')
    expect(resolveArtKey('kaesekrainer', ' käsekrainer ')).toBe('kaesekrainer')
    expect(resolveArtKey('kaesekrainer', 'Melange')).toBe('kaffee')
    expect(resolveArtKey('kaesekrainer', 'Tagesteller')).toBe('monogram')
    expect(resolveArtKey('cola', 'Eistee Pfirsich')).toBe('cola')
    expect(resolveArtKey('artikel-abc', 'Zuckerl')).toBe('monogram')
    expect(monogramOf('')).toBe('?')
  })

  it('leitet Tastenfarben aus Warengruppe oder eigener Farbe ab', () => {
    expect([0, 1, 2, 6].map(categoryTone)).toEqual(['orange', 'blue', 'green', 'orange'])
    expect(resolveTone('auto', 1)).toBe('blue')
    expect(resolveTone('violet', 1)).toBe('violet')
  })
})

it('weist gemischten Text mit Richtungszeichen in allen bearbeitbaren Feldern zurück', () => {
  for (const mark of ['\u061c', '\u200e', '\u200f', '\u202a', '\u202b', '\u202c', '\u202d', '\u202e', '\u2066', '\u2067', '\u2068', '\u2069']) {
    const catalog = createDefaultCatalog()
    const product = catalog.products[0]!
    const invalid = 'Käse' + mark
    product.buttonLabel = product.name = product.extras[0]!.name = catalog.categories[0]!.label = invalid
    expect(validateCatalog(catalog).filter(i => i.message.includes('Steuerzeichen'))).toHaveLength(4)
    expect(() => normalizeCatalog(catalog)).toThrow()
    expect(normalizeCatalog(catalog, true).products[0]!.name).toBe(invalid)
  }
})

describe('manuelle Artikelsymbole', () => {
  it('kennt genau die 16 gezeichneten Symbole mit deutschen Bezeichnungen', () => {
    expect(BUTTON_ART_KEYS).toHaveLength(16)
    expect(new Set(BUTTON_ART_KEYS).size).toBe(16)
    for (const key of BUTTON_ART_KEYS) {
      expect(isButtonArt(key)).toBe(true)
      expect(ART_LABELS[key]).toMatch(/\S/)
    }
    expect(isButtonArt('auto')).toBe(true)
    expect(isButtonArt('monogram')).toBe(false)
    expect(isButtonArt('<svg>')).toBe(false)
  })

  it('setzt fehlende Symbole beim Klonen, Normalisieren und im Startsortiment auf auto', () => {
    expect(createDefaultCatalog().products.every(product => product.buttonArt === 'auto')).toBe(true)
    const legacy = { revision: 1, categories: [...PRODUCT_CATEGORIES], products: [makeProduct()] } as Catalog
    delete (legacy.products[0] as Partial<CatalogProduct>).buttonArt
    expect(validateCatalog(legacy)).toEqual([])
    expect(cloneCatalog(legacy).products[0]!.buttonArt).toBe('auto')
    expect(normalizeCatalog(legacy).products[0]!.buttonArt).toBe('auto')
    expect(buttonArtOf({})).toBe('auto')
  })

  it('übernimmt ein gewähltes Symbol in Kopien und lehnt unbekannte Symbole beim Speichern ab', () => {
    const catalog: Catalog = { revision: 1, categories: [...PRODUCT_CATEGORIES], products: [makeProduct({ buttonArt: 'pommes' })] }
    const copy = cloneCatalog(catalog)
    expect(copy.products[0]!.buttonArt).toBe('pommes')
    expect(normalizeCatalog(catalog).products[0]!.buttonArt).toBe('pommes')

    const broken = cloneCatalog(catalog)
    ;(broken.products[0] as { buttonArt: string }).buttonArt = 'rakete'
    expect(validateCatalog(broken)).toEqual([
      { key: issueKey.product('artikel-test', 'buttonArt'), message: 'Bitte ein Symbol aus der Galerie wählen.' },
    ])
    expect(() => normalizeCatalog(broken)).toThrow(CatalogValidationError)
    // Gespeicherte Stände sperren die Kasse nicht, sondern fallen auf Automatik zurück.
    expect(normalizeCatalog(broken, true).products[0]!.buttonArt).toBe('auto')
  })

  it('bevorzugt das manuelle Symbol vor Name und ID, auch nach Umbenennung', () => {
    expect(resolveButtonArt('artikel-1', 'Kebab Box', 'kaffee')).toBe('kaffee')
    expect(resolveButtonArt('artikel-1', 'Hausgemachter Eistee', 'kaffee')).toBe('kaffee')
    expect(resolveButtonArt('bosna', 'Bosna', 'radler')).toBe('radler')
    expect(resolveButtonArt('artikel-1', 'Zuckerl', 'apfelstrudel')).toBe('apfelstrudel')
  })

  it('nutzt bei auto oder fehlendem Wert unverändert die bisherige Zuordnung', () => {
    const cases: [string, string | undefined][] = [
      ['kaesekrainer', 'Käsekrainer'], ['kaesekrainer', 'Melange'], ['artikel-1', 'Kebab Box Pepsi'],
      ['artikel-5', 'Zuckerl'], ['bosna', undefined], ['artikel-2', ''],
    ]
    for (const [id, name] of cases) {
      expect(resolveButtonArt(id, name, 'auto')).toBe(resolveArtKey(id, name))
      expect(resolveButtonArt(id, name)).toBe(resolveArtKey(id, name))
      expect(resolveButtonArt(id, name, 'unbekannt')).toBe(resolveArtKey(id, name))
    }
  })
})
