import { describe, expect, it } from 'vitest'
import { PRODUCTS, PRODUCT_CATEGORIES, type Product } from '../app/domain/catalog'
import {
  addProduct,
  calculateLineTotalCents,
  calculateTotalCents,
  countItems,
  createRequestId,
  createSaleRequest,
  formatEuro,
  incrementLine,
  MAX_NOTE_LENGTH,
  MAX_QUANTITY,
  nextRequestId,
  removeLine,
  setLineQuantity,
  type Payment,
  type SaleLine,
} from '../app/domain/register'

const kaesekrainer: Product = {
  productId: 'kaesekrainer',
  name: 'Käsekrainer',
  unitPriceCents: 450,
  categoryId: 'speisen',
  vatRate: 10,
  extras: [
    { id: 'extra-kase', name: 'Extra Käse', priceCents: 100 },
    { id: 'roestzwiebeln', name: 'Röstzwiebeln', priceCents: 50 },
    { id: 'scharf', name: 'Scharf', priceCents: 0 },
  ],
}

const ayran: Product = {
  productId: 'ayran',
  name: 'Ayran',
  unitPriceCents: 250,
  categoryId: 'getraenke',
  vatRate: 10,
  extras: [],
}

function line(unitPriceCents: number, quantity: number, productId = 'test'): SaleLine {
  return {
    lineId: productId,
    productId,
    name: 'Testartikel',
    unitPriceCents,
    quantity,
    extras: [],
    note: '',
    vatRate: 10,
  }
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

  it('enthält für jedes Produkt ganzzahlige Steuersätze 10 oder 20', () => {
    for (const product of PRODUCTS) {
      expect([4.9, 10, 20]).toContain(product.vatRate)
    }
    expect(PRODUCTS.find(product => product.productId === 'kaesekrainer')?.vatRate).toBe(10)
    expect(PRODUCTS.find(product => product.productId === 'ayran')?.vatRate).toBe(10)
  })

  it('bietet passende Extras für mehrere Speisen an', () => {
    const productsWithExtras = PRODUCTS.filter(product => product.extras.length > 0)
    expect(productsWithExtras.length).toBeGreaterThanOrEqual(5)
    expect(productsWithExtras.map(product => product.productId)).toEqual(
      expect.arrayContaining(['kaesekrainer', 'duerum', 'pommes', 'leberkaes-semmel']),
    )

    for (const product of PRODUCTS) {
      expect(Array.isArray(product.extras)).toBe(true)
      const extraIds = product.extras.map(extra => extra.id)
      expect(new Set(extraIds).size).toBe(extraIds.length)
      for (const extra of product.extras) {
        expect(typeof extra.id).toBe('string')
        expect(extra.id.trim()).not.toBe('')
        expect(typeof extra.name).toBe('string')
        expect(extra.name.trim()).not.toBe('')
        expect(Number.isSafeInteger(extra.priceCents)).toBe(true)
        expect(extra.priceCents).toBeGreaterThanOrEqual(0)
      }
    }
  })
})

describe('Bestellpositionen', () => {
  it('fügt ein Produkt hinzu und erhöht bei erneutem Antippen die Menge', () => {
    const first = addProduct([], kaesekrainer)
    expect(first).toEqual([
      {
        lineId: 'kaesekrainer',
        productId: 'kaesekrainer',
        name: 'Käsekrainer',
        unitPriceCents: 450,
        quantity: 1,
        extras: [],
        note: '',
        vatRate: 10,
      },
    ])

    const second = addProduct(first, kaesekrainer)
    expect(second).toEqual([
      {
        lineId: 'kaesekrainer',
        productId: 'kaesekrainer',
        name: 'Käsekrainer',
        unitPriceCents: 450,
        quantity: 2,
        extras: [],
        note: '',
        vatRate: 10,
      },
    ])
    expect(first[0].quantity).toBe(1)
  })

  it('legt unterschiedliche Produkte als getrennte Positionen an', () => {
    const order = addProduct(addProduct([], kaesekrainer), ayran)

    expect(order).toHaveLength(2)
    expect(order.map(item => item.productId)).toEqual(['kaesekrainer', 'ayran'])
    expect(order.map(item => item.vatRate)).toEqual([10, 10])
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
        lineId: 'kaesekrainer',
        productId: 'kaesekrainer',
        name: 'Käsekrainer',
        unitPriceCents: 450,
        quantity: 1,
        extras: [],
        note: '',
        vatRate: 10,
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

  it('speichert vollständige Katalog-Extras, Notiz und Steuersatz an der Position', () => {
    const extraKase = kaesekrainer.extras[0]
    const order = addProduct([], kaesekrainer, {
      extras: [extraKase],
      note: 'Ohne Zwiebel',
    })

    expect(order).toHaveLength(1)
    expect(order[0].lineId.trim()).not.toBe('')
    expect(order[0].productId).toBe('kaesekrainer')
    expect(order[0].unitPriceCents).toBe(450)
    expect(order[0].extras).toEqual([{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }])
    expect(order[0].note).toBe('Ohne Zwiebel')
    expect(order[0].vatRate).toBe(10)
    expect(calculateLineTotalCents(order[0])).toBe(550)
    expect(calculateTotalCents(order)).toBe(550)
  })

  it('akzeptiert kostenlose Extras und kopiert sie unabhängig vom Katalog', () => {
    const freeExtra = kaesekrainer.extras[2]
    const order = addProduct([], kaesekrainer, { extras: [freeExtra] })
    const copy = structuredClone(kaesekrainer)

    expect(order[0].extras).toEqual([{ id: 'scharf', name: 'Scharf', priceCents: 0 }])
    expect(order[0].extras[0]).not.toBe(freeExtra)
    copy.extras[0].priceCents = 999
    expect(order[0].extras).toEqual([{ id: 'scharf', name: 'Scharf', priceCents: 0 }])
  })

  it('hält Varianten desselben Artikels über lineId getrennt', () => {
    const extra = kaesekrainer.extras[0]
    const plain = addProduct([], kaesekrainer)
    const variantOrder = addProduct(plain, kaesekrainer, {
      extras: [extra],
      note: 'Scharf bitte',
    })

    expect(variantOrder).toHaveLength(2)
    expect(variantOrder[0].lineId).toBe('kaesekrainer')
    expect(variantOrder[0].quantity).toBe(1)
    expect(variantOrder[1].productId).toBe('kaesekrainer')
    expect(variantOrder[1].lineId).not.toBe('kaesekrainer')
    expect(variantOrder[1].lineId.trim()).not.toBe('')
    expect(variantOrder[1].extras).toEqual([extra])
    expect(variantOrder[1].note).toBe('Scharf bitte')

    const variantId = variantOrder[1].lineId
    const changed = setLineQuantity(variantOrder, variantId, 3)
    expect(changed[0].quantity).toBe(1)
    expect(changed[1].quantity).toBe(3)
    expect(calculateTotalCents(changed)).toBe(450 + 550 * 3)

    const incremented = incrementLine(changed, variantId, -1)
    expect(incremented[0].quantity).toBe(1)
    expect(incremented[1].quantity).toBe(2)

    const removed = removeLine(incremented, variantId)
    expect(removed).toHaveLength(1)
    expect(removed[0].lineId).toBe('kaesekrainer')

    const mergedPlain = addProduct(variantOrder, kaesekrainer)
    expect(mergedPlain[0].quantity).toBe(2)
    expect(mergedPlain[1].quantity).toBe(1)
    expect(mergedPlain).toHaveLength(2)
  })

  it('unterstützt explizite Positions-IDs und lehnt doppelte IDs ab', () => {
    const order = addProduct([], kaesekrainer, { lineId: ' k-1 ' })
    expect(order[0].lineId).toBe(' k-1 ')
    expect(() => addProduct(order, kaesekrainer, { lineId: ' k-1 ' })).toThrow(/bereits vergeben/i)
  })

  it('weist unbekannte, veränderte oder doppelte Extras sowie zu lange Notizen zurück', () => {
    const extra = kaesekrainer.extras[0]

    expect(() => addProduct([], kaesekrainer, {
      extras: [{ ...extra, priceCents: 1 }],
    })).toThrow(/passt nicht/i)
    expect(() => addProduct([], kaesekrainer, {
      extras: [{ ...extra, name: 'Falsch' }],
    })).toThrow(/passt nicht/i)
    expect(() => addProduct([], kaesekrainer, {
      extras: [{ id: 'unbekannt', name: 'Unbekannt', priceCents: 10 }],
    })).toThrow(/passt nicht/i)
    expect(() => addProduct([], kaesekrainer, {
      extras: [extra, { ...extra }],
    })).toThrow(/mehrfach/i)
    expect(() => addProduct([], kaesekrainer, {
      note: 'x'.repeat(MAX_NOTE_LENGTH + 1),
    })).toThrow(RangeError)
    expect(addProduct([], kaesekrainer, { note: 'x'.repeat(MAX_NOTE_LENGTH) })[0].note)
      .toHaveLength(MAX_NOTE_LENGTH)
    expect(() => addProduct([], { ...kaesekrainer, vatRate: 7 as 10 })).toThrow(RangeError)
    expect(() => addProduct([], {
      ...kaesekrainer,
      extras: [{ id: 'negativ', name: 'Negativ', priceCents: -1 }],
    })).toThrow(RangeError)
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

  it('berechnet Vielfache, Extras und Summen exakt in Cent', () => {
    const order = setLineQuantity(
      setLineQuantity(addProduct(addProduct([], kaesekrainer), ayran), 'kaesekrainer', 3),
      'ayran',
      2,
    )
    expect(calculateTotalCents(order)).toBe(450 * 3 + 250 * 2)

    const withExtra = addProduct([], kaesekrainer, {
      extras: [kaesekrainer.extras[0]],
    })
    expect(calculateLineTotalCents({ ...withExtra[0], quantity: 3 })).toBe(550 * 3)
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

  it('weist ungültige Extras, Steuersätze und Summen oberhalb des sicheren Bereichs zurück', () => {
    expect(() => calculateTotalCents([{
      ...line(100, 1),
      extras: [{ id: 'x', name: 'X', priceCents: -1 }],
    }])).toThrow(RangeError)
    expect(() => calculateTotalCents([{
      ...line(100, 1),
      extras: [{ id: 'x', name: 'X', priceCents: Number.MAX_SAFE_INTEGER }],
      quantity: 2,
    }])).toThrow(RangeError)
    expect(() => calculateTotalCents([{
      ...line(100, 1),
      vatRate: 7 as 10,
    }])).toThrow(RangeError)
    expect(() => calculateTotalCents([{
      ...line(100, 1),
      extras: 'keine Liste' as unknown as SaleLine['extras'],
    }])).toThrow(/Liste/i)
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
  const cashPayment: Payment = {
    method: 'cash',
    amountCents: 700,
    tenderedCents: 700,
    confirmed: true,
  }

  it('lehnt eine leere Bestellung ab', () => {
    expect(() => createSaleRequest([], 'req-1')).toThrow(/leer/i)
    expect(() => createSaleRequest(
      { lines: [], note: '', discountCents: 0 },
      'req-1',
      [cashPayment],
    )).toThrow(/leer/i)
  })

  it('erstellt eine unveränderliche Momentaufnahme der Bestellung', () => {
    const order = addProduct(addProduct([], kaesekrainer), ayran)
    const draft = { lines: order, note: 'Mitnehmen', discountCents: 0 }
    const request = createSaleRequest(draft, 'req-1', [cashPayment])

    expect(request.requestId).toBe('req-1')
    expect(request.lines).toEqual(order)
    expect(request.note).toBe('Mitnehmen')
    expect(request.discountCents).toBe(0)
    expect(request.lines).not.toBe(order)
    expect(request.lines[0]).not.toBe(order[0])
    expect(request.payments).not.toBe(draft)
    expect(request.payments).toHaveLength(1)
    expect(request.payments[0]).not.toBe(cashPayment)
    expect(Object.isFrozen(request)).toBe(true)
    expect(Object.isFrozen(request.lines)).toBe(true)
    expect(Object.isFrozen(request.lines[0])).toBe(true)
    expect(Object.isFrozen(request.payments)).toBe(true)
    expect(Object.isFrozen(request.payments[0])).toBe(true)

    order[0].quantity = 99
    draft.note = 'Geändert'
    cashPayment.tenderedCents = 9999
    expect(request.lines[0].quantity).toBe(1)
    expect(request.note).toBe('Mitnehmen')
    expect(request.payments[0].tenderedCents).toBe(700)
  })

  it('weist doppelte Positions-IDs und fehlende Buchungs-IDs zurück', () => {
    const duplicateLines = [line(100, 1, 'a'), line(100, 2, 'a')]
    expect(() => createSaleRequest(duplicateLines, 'req-1')).toThrow(/mehrfach/i)
    expect(() => createSaleRequest([line(100, 1, 'a')], '   ')).toThrow(/Buchungs-ID/i)
  })

  it('erlaubt Varianten desselben Artikels mit unterschiedlichen Positions-IDs', () => {
    const lines = [
      line(100, 1, 'a'),
      { ...line(100, 1, 'a'), lineId: 'a-scharf', note: 'Scharf' },
    ]
    const request = createSaleRequest(
      { lines, note: '', discountCents: 0 },
      'req-variants',
      [{
        method: 'cash',
        amountCents: 200,
        tenderedCents: 200,
        confirmed: true,
      }],
    )
    expect(request.lines).toHaveLength(2)
    expect(request.lines.map(item => item.lineId)).toEqual(['a', 'a-scharf'])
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

it('rechnet begünstigtes Mitnahmegebäck, Service und Joghurtgetränke in drei Gruppen', async () => {
  const { calculateOrderSummary, validatePayments } = await import('../app/domain/register')
  const bread = PRODUCTS.find(p => p.productId === 'kornspitz')!
  const drink = PRODUCTS.find(p => p.productId === 'ayran')!
  const cola = PRODUCTS.find(p => p.productId === 'cola')!
  const lines = [bread, drink, cola].reduce((order, p) => addProduct(order, p), [] as SaleLine[])
  const taxes = (discountCents: number) => calculateOrderSummary({ lines, note: '', discountCents }).vatGroups.map(g => g.vatCents)
  expect(taxes(0)).toEqual([10, 23, 48])
  expect(taxes(76)).toEqual([9, 20, 44])
  for (const extra of bread.extras) expect(addProduct([], bread, { extras: [extra] })[0]!.vatRate).toBe(10)
  const cash = { method: 'cash' as const, amountCents: 490, tenderedCents: 490, confirmed: false }
  expect(() => validatePayments([cash], 490)).toThrow(/bestätigt/)
  expect(() => validatePayments([{ ...cash, method: 'card', confirmed: true }, cash], 980)).toThrow(/bestätigt/)
})
