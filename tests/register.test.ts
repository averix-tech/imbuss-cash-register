import { describe, expect, it } from 'vitest'
import { PRODUCTS, PRODUCT_CATEGORIES, type Product } from '../app/domain/catalog'
import {
  addProduct,
  calculateTotalCents,
  countItems,
  createRequestId,
  createSaleRequest,
  formatEuro,
  incrementLine,
  MAX_QUANTITY,
  nextRequestId,
  removeLine,
  setLineQuantity,
  type SaleLine,
} from '../app/domain/register'

const kaesekrainer: Product = {
  productId: 'kaesekrainer',
  name: 'Käsekrainer',
  unitPriceCents: 450,
  categoryId: 'speisen',
}

const ayran: Product = {
  productId: 'ayran',
  name: 'Ayran',
  unitPriceCents: 250,
  categoryId: 'getraenke',
}

function line(unitPriceCents: number, quantity: number, productId = 'test'): SaleLine {
  return { productId, name: 'Testartikel', unitPriceCents, quantity }
}

describe('Artikelkatalog', () => {
  it('enthält österreichische Imbiss-Beispiele mit ganzzahligen Centpreisen', () => {
    const names = PRODUCTS.map(product => product.name)

    expect(names).toEqual(
      expect.arrayContaining(['Käsekrainer', 'Pommes', 'Dürüm', 'Ayran', 'Mineralwasser']),
    )
    for (const product of PRODUCTS) {
      expect(Number.isSafeInteger(product.unitPriceCents)).toBe(true)
      expect(product.unitPriceCents).toBeGreaterThan(0)
    }
  })

  it('ordnet jedes Produkt einer bekannten Kategorie zu', () => {
    const categoryIds = PRODUCT_CATEGORIES.map(category => category.id)

    for (const product of PRODUCTS) {
      expect(categoryIds).toContain(product.categoryId)
    }
  })
})

describe('Bestellpositionen', () => {
  it('fügt ein Produkt hinzu und erhöht bei erneutem Antippen die Menge', () => {
    const first = addProduct([], kaesekrainer)
    expect(first).toEqual([
      {
        productId: 'kaesekrainer',
        name: 'Käsekrainer',
        unitPriceCents: 450,
        quantity: 1,
      },
    ])

    const second = addProduct(first, kaesekrainer)
    expect(second).toEqual([
      {
        productId: 'kaesekrainer',
        name: 'Käsekrainer',
        unitPriceCents: 450,
        quantity: 2,
      },
    ])
    expect(first[0].quantity).toBe(1)
  })

  it('legt unterschiedliche Produkte als getrennte Positionen an', () => {
    const order = addProduct(addProduct([], kaesekrainer), ayran)

    expect(order).toHaveLength(2)
    expect(order.map(item => item.productId)).toEqual(['kaesekrainer', 'ayran'])
  })

  it('ändert Mengen und berechnet die Summe sofort neu', () => {
    let order = addProduct(addProduct([], kaesekrainer), ayran)
    expect(calculateTotalCents(order)).toBe(700)

    order = incrementLine(order, 'kaesekrainer', 1)
    expect(order[0].quantity).toBe(2)
    expect(calculateTotalCents(order)).toBe(1150)

    order = incrementLine(order, 'kaesekrainer', -1)
    expect(order[0].quantity).toBe(1)
    expect(calculateTotalCents(order)).toBe(700)

    order = setLineQuantity(order, 'ayran', 4)
    expect(order[1].quantity).toBe(4)
    expect(calculateTotalCents(order)).toBe(1450)
  })

  it('entfernt eine Position vollständig und lässt andere Positionen unverändert', () => {
    const order = addProduct(addProduct([], kaesekrainer), ayran)
    const withoutAyran = removeLine(order, 'ayran')

    expect(withoutAyran).toEqual([
      {
        productId: 'kaesekrainer',
        name: 'Käsekrainer',
        unitPriceCents: 450,
        quantity: 1,
      },
    ])
    expect(order).toHaveLength(2)
    expect(calculateTotalCents(withoutAyran)).toBe(450)
  })

  it('entfernt eine Position auch durch Setzen der Menge auf 0', () => {
    const order = addProduct(addProduct([], kaesekrainer), ayran)
    const updated = setLineQuantity(order, 'kaesekrainer', 0)

    expect(updated.map(item => item.productId)).toEqual(['ayran'])
  })

  it('zählt einzelne Artikel über alle Positionen', () => {
    const order = setLineQuantity(
      addProduct(addProduct([], kaesekrainer), ayran),
      'kaesekrainer',
      3,
    )
    expect(countItems(order)).toBe(4)
  })

  it('weist ungültige Mengen und Preise zurück', () => {
    expect(() => setLineQuantity([line(100, 1)], 'test', -1)).toThrow(RangeError)
    expect(() => setLineQuantity([line(100, 1)], 'test', 1.5)).toThrow(RangeError)
    expect(() => incrementLine([line(100, 1)], 'test', 0.5)).toThrow(RangeError)
    expect(() => calculateTotalCents([line(4.5, 1)])).toThrow(RangeError)
    expect(() => calculateTotalCents([line(0, 1)])).toThrow(RangeError)
    expect(() => calculateTotalCents([line(Number.MAX_SAFE_INTEGER, 2)])).toThrow(RangeError)
    expect(() => calculateTotalCents([line(100, 0)])).toThrow(RangeError)
    expect(() => addProduct([], { ...kaesekrainer, unitPriceCents: 4.5 })).toThrow(RangeError)
  })
})

describe('Centgenaue Berechnung und Formatierung', () => {
  it('summiert ohne Gleitkommafehler', () => {
    const order: SaleLine[] = [
      line(10, 3, 'a'),
      line(20, 3, 'b'),
      line(115, 3, 'c'),
      line(1999, 3, 'd'),
    ]

    expect(calculateTotalCents(order)).toBe(30 + 60 + 345 + 5997)
  })

  it('berechnet Vielfache und Summen exakt in Cent', () => {
    const order = setLineQuantity(
      setLineQuantity(addProduct(addProduct([], kaesekrainer), ayran), 'kaesekrainer', 3),
      'ayran',
      2,
    )

    expect(calculateTotalCents(order)).toBe(450 * 3 + 250 * 2)
  })

  it('liefert für eine leere Bestellung 0 Cent', () => {
    expect(calculateTotalCents([])).toBe(0)
    expect(countItems([])).toBe(0)
  })

  it('formatiert Beträge de-AT in Euro mit zwei Nachkommastellen', () => {
    const norm = (value: string) => value.replace(/\u00a0/g, ' ')

    expect(norm(formatEuro(0))).toMatch(/€\s?0,00/)
    expect(norm(formatEuro(450))).toMatch(/€\s?4,50/)
    expect(norm(formatEuro(123456))).toMatch(/€\s?1\.234,56/)
    expect(norm(formatEuro(5))).toMatch(/€\s?0,05/)
  })

  it('formatiert große sichere Centbeträge ohne Präzisionsverlust', () => {
    const norm = (value: string) => value.replace(/\u00a0/g, ' ')

    expect(norm(formatEuro(9_007_199_254_740_987))).toBe('€ 90.071.992.547.409,87')
    expect(norm(formatEuro(Number.MAX_SAFE_INTEGER))).toBe('€ 90.071.992.547.409,91')
    expect(norm(formatEuro(9_007_199_254_740_900))).toBe('€ 90.071.992.547.409,00')
  })

  it('formatiert negative Beträge und kleine Centwerte exakt', () => {
    const norm = (value: string) => value.replace(/\u00a0/g, ' ')

    expect(norm(formatEuro(-1))).toBe('-€ 0,01')
    expect(norm(formatEuro(-450))).toBe('-€ 4,50')
    expect(norm(formatEuro(-9_007_199_254_740_987))).toBe('-€ 90.071.992.547.409,87')
    expect(norm(formatEuro(1))).toBe('€ 0,01')
    expect(norm(formatEuro(99))).toBe('€ 0,99')
    expect(norm(formatEuro(100))).toBe('€ 1,00')
  })

  it('weist nicht-ganzzahlige Beträge beim Formatieren zurück', () => {
    expect(() => formatEuro(4.5)).toThrow(RangeError)
    expect(() => formatEuro(Number.NaN)).toThrow(RangeError)
    expect(() => formatEuro(Number.POSITIVE_INFINITY)).toThrow(RangeError)
  })
})

describe('Mengengrenze', () => {
  const limitMessage = /Menge darf höchstens 1000000 betragen\./

  it('exportiert die maximale Menge 1.000.000', () => {
    expect(MAX_QUANTITY).toBe(1_000_000)
  })

  it('addProduct erlaubt die Grenze und lehnt Überschreitung ohne Änderung ab', () => {
    const belowLimit = setLineQuantity(
      addProduct([], kaesekrainer),
      'kaesekrainer',
      MAX_QUANTITY - 1,
    )
    const atLimit = addProduct(belowLimit, kaesekrainer)

    expect(atLimit[0].quantity).toBe(MAX_QUANTITY)
    const snapshot = structuredClone(atLimit)
    expect(() => addProduct(atLimit, kaesekrainer)).toThrow(RangeError)
    expect(() => addProduct(atLimit, kaesekrainer)).toThrow(limitMessage)
    expect(atLimit).toEqual(snapshot)
  })

  it('setLineQuantity akzeptiert die Grenze, lehnt Überschreitung ab und entfernt bei 0', () => {
    const order = addProduct([], kaesekrainer)
    const snapshot = structuredClone(order)

    expect(setLineQuantity(order, 'kaesekrainer', MAX_QUANTITY)[0].quantity).toBe(MAX_QUANTITY)
    expect(() => setLineQuantity(order, 'kaesekrainer', MAX_QUANTITY + 1)).toThrow(RangeError)
    expect(() => setLineQuantity(order, 'kaesekrainer', MAX_QUANTITY + 1)).toThrow(limitMessage)
    expect(order).toEqual(snapshot)
    expect(setLineQuantity(order, 'kaesekrainer', 0)).toEqual([])
    expect(order).toEqual(snapshot)
  })

  it('incrementLine erlaubt die Grenze und lehnt Überschreitung ohne Änderung ab', () => {
    const atLimit = setLineQuantity(
      addProduct([], kaesekrainer),
      'kaesekrainer',
      MAX_QUANTITY,
    )
    const snapshot = structuredClone(atLimit)

    expect(incrementLine(atLimit, 'kaesekrainer', -1)[0].quantity).toBe(MAX_QUANTITY - 1)
    expect(() => incrementLine(atLimit, 'kaesekrainer', 1)).toThrow(RangeError)
    expect(() => incrementLine(atLimit, 'kaesekrainer', 1)).toThrow(limitMessage)
    expect(atLimit).toEqual(snapshot)
  })

  it('calculateTotalCents akzeptiert die Grenze und lehnt Überschreitung ab', () => {
    const atLimit = [line(450, MAX_QUANTITY, 'kaesekrainer')]

    expect(calculateTotalCents(atLimit)).toBe(450 * MAX_QUANTITY)
    expect(() => calculateTotalCents([line(450, MAX_QUANTITY + 1, 'kaesekrainer')])).toThrow(
      RangeError,
    )
    expect(() => calculateTotalCents([line(450, MAX_QUANTITY + 1, 'kaesekrainer')])).toThrow(
      limitMessage,
    )
  })

  it('createSaleRequest lehnt Mengen über der Grenze ab', () => {
    const atLimit = [line(450, MAX_QUANTITY, 'kaesekrainer')]
    const request = createSaleRequest(atLimit, 'req-limit')

    expect(request.lines[0].quantity).toBe(MAX_QUANTITY)
    expect(() =>
      createSaleRequest([line(450, MAX_QUANTITY + 1, 'kaesekrainer')], 'req-over'),
    ).toThrow(RangeError)
    expect(() =>
      createSaleRequest([line(450, MAX_QUANTITY + 1, 'kaesekrainer')], 'req-over'),
    ).toThrow(limitMessage)
  })
})

describe('Verkaufsanfrage und Buchungs-ID', () => {
  it('lehnt eine leere Bestellung ab', () => {
    expect(() => createSaleRequest([], 'req-1')).toThrow(/leer/i)
  })

  it('erstellt eine unveränderliche Momentaufnahme der Bestellung', () => {
    const order = addProduct(addProduct([], kaesekrainer), ayran)
    const request = createSaleRequest(order, 'req-1')

    expect(request.requestId).toBe('req-1')
    expect(request.lines).toEqual(order)
    expect(request.lines).not.toBe(order)
    expect(request.lines[0]).not.toBe(order[0])

    order[0].quantity = 99
    expect(request.lines[0].quantity).toBe(1)
  })

  it('weist doppelte Artikelpositionen und fehlende Buchungs-IDs zurück', () => {
    const duplicateLines = [line(100, 1, 'a'), line(100, 2, 'a')]
    expect(() => createSaleRequest(duplicateLines, 'req-1')).toThrow(/mehrfach/i)
    expect(() => createSaleRequest([line(100, 1, 'a')], '   ')).toThrow(/Buchungs-ID/i)
  })

  it('erzeugt eindeutige Buchungs-IDs für neue Verkäufe', () => {
    const ids = new Set(Array.from({ length: 100 }, () => createRequestId()))
    expect(ids.size).toBe(100)
    for (const id of ids) {
      expect(id.length).toBeGreaterThan(8)
    }
  })

  it('behält die ID einer fehlgeschlagenen Buchung für den erneuten Versuch bei', () => {
    const failedId = createRequestId()
    let generated = 0
    const generate = () => {
      generated += 1
      return `neu-${generated}`
    }

    expect(nextRequestId(failedId, generate)).toBe(failedId)
    expect(nextRequestId(null, generate)).toBe('neu-1')
    expect(nextRequestId('', generate)).toBe('neu-2')
    expect(generated).toBe(2)
  })
})
