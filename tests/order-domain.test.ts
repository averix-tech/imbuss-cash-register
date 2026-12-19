import { describe, expect, it } from 'vitest'
import {
  calculateFixedDiscount,
  calculateLineTotalCents,
  calculateOrderSummary,
  calculatePercentageDiscount,
  calculateTotalCents,
  createOrderDraft,
  createParkedOrder,
  createSaleRequest,
  createSaleResult,
  MAX_NOTE_LENGTH,
  MAX_ORDER_NAME_LENGTH,
  validatePayments,
  type OrderDraft,
  type Payment,
  type SaleLine,
} from '../app/domain/register'

function saleLine(
  overrides: Partial<SaleLine> & Pick<SaleLine, 'lineId' | 'unitPriceCents' | 'quantity'>,
): SaleLine {
  return {
    productId: overrides.lineId,
    name: 'Testartikel',
    extras: [],
    note: '',
    vatRate: 10,
    ...overrides,
  }
}

function mainLines(): SaleLine[] {
  return [
    saleLine({
      lineId: 'k1',
      productId: 'kaesekrainer',
      name: 'Käsekrainer',
      unitPriceCents: 450,
      quantity: 2,
      extras: [{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }],
      note: 'Scharf',
      vatRate: 10,
    }),
    saleLine({
      lineId: 'd1',
      productId: 'duerum',
      name: 'Dürüm',
      unitPriceCents: 650,
      quantity: 1,
      extras: [
        { id: 'extra-fleisch', name: 'Extra Fleisch', priceCents: 200 },
        { id: 'knoblauchsauce', name: 'Knoblauchsauce', priceCents: 50 },
      ],
      vatRate: 10,
    }),
    saleLine({
      lineId: 'c1',
      productId: 'cola',
      name: 'Cola',
      unitPriceCents: 290,
      quantity: 3,
      vatRate: 20,
    }),
  ]
}

function mainDraft(discountCents = 100): OrderDraft {
  return { lines: mainLines(), note: 'Abholung 12:30', discountCents }
}

function splitPayments(): Payment[] {
  return [
    { method: 'cash', amountCents: 1000, tenderedCents: 2000, confirmed: true },
    { method: 'card', amountCents: 1770, tenderedCents: 1770, confirmed: true },
  ]
}

describe('Positionssummen mit Extras und Mengen', () => {
  it('rechnet Grundpreis plus Extras mal Menge exakt in Cent', () => {
    const lines = mainLines()
    expect(calculateLineTotalCents(lines[0])).toBe(1100)
    expect(calculateLineTotalCents(lines[1])).toBe(900)
    expect(calculateLineTotalCents(lines[2])).toBe(870)
    expect(calculateTotalCents(lines)).toBe(2870)
  })

  it('zählt kostenlose Extras mit und validiert die Positionsdaten', () => {
    const free = saleLine({
      lineId: 'f1',
      unitPriceCents: 450,
      quantity: 2,
      extras: [{ id: 'scharf', name: 'Scharf', priceCents: 0 }],
    })
    expect(calculateLineTotalCents(free)).toBe(900)
    expect(() => calculateLineTotalCents({ ...free, lineId: ' ' })).toThrow(/Positions-ID/i)
    expect(() => calculateLineTotalCents({ ...free, note: 'x'.repeat(MAX_NOTE_LENGTH + 1) }))
      .toThrow(RangeError)
    expect(() => calculateLineTotalCents({
      ...free,
      extras: [{ id: 'x', name: 'X', priceCents: 1.5 }],
    })).toThrow(RangeError)
    expect(() => calculateLineTotalCents({
      ...free,
      extras: [{ id: 'x', name: 'X', priceCents: 10 }, { id: 'x', name: 'X', priceCents: 10 }],
    })).toThrow(/mehrfach/i)
  })
})

describe('Bestellübersicht, Rabatte und österreichische USt', () => {
  it('verteilt einen Rabatt proportional nach größtem Rest und gruppiert nach Steuersatz', () => {
    const summary = calculateOrderSummary(mainDraft(100))

    expect(summary).toEqual({
      itemCount: 6,
      subtotalCents: 2870,
      discountCents: 100,
      totalCents: 2770,
      lineSummaries: [
        { lineId: 'k1', grossCents: 1100, discountCents: 38, totalCents: 1062 },
        { lineId: 'd1', grossCents: 900, discountCents: 32, totalCents: 868 },
        { lineId: 'c1', grossCents: 870, discountCents: 30, totalCents: 840 },
      ],
      vatGroups: [
        { vatRate: 10, grossCents: 1930, netCents: 1755, vatCents: 175 },
        { vatRate: 20, grossCents: 840, netCents: 700, vatCents: 140 },
      ],
    })
  })

  it('berechnet die USt-Gruppen auch ohne Rabatt exakt', () => {
    const summary = calculateOrderSummary(mainDraft(0))

    expect(summary.totalCents).toBe(2870)
    expect(summary.vatGroups).toEqual([
      { vatRate: 10, grossCents: 2000, netCents: 1818, vatCents: 182 },
      { vatRate: 20, grossCents: 870, netCents: 725, vatCents: 145 },
    ])
    expect(summary.vatGroups.reduce((sum, group) => sum + group.netCents, 0)).toBe(2870 - 327)
  })

  it('entscheidet Gleichstände bei Restcent nach Positionsindex', () => {
    const lines = [
      saleLine({ lineId: 'a', unitPriceCents: 100, quantity: 1, vatRate: 10 }),
      saleLine({ lineId: 'b', unitPriceCents: 100, quantity: 1, vatRate: 20 }),
      saleLine({ lineId: 'c', unitPriceCents: 100, quantity: 1, vatRate: 10 }),
    ]
    const summary = calculateOrderSummary({ lines, note: '', discountCents: 2 })

    expect(summary.lineSummaries.map(line => line.discountCents)).toEqual([1, 1, 0])
    expect(summary.lineSummaries.map(line => line.totalCents)).toEqual([99, 99, 100])
    expect(summary.totalCents).toBe(298)
    expect(summary.vatGroups).toEqual([
      { vatRate: 10, grossCents: 199, netCents: 181, vatCents: 18 },
      { vatRate: 20, grossCents: 99, netCents: 82, vatCents: 17 },
    ])
  })

  it('rundet enthaltene USt kaufmännisch auf ganze Cent', () => {
    const twenty = calculateOrderSummary({
      lines: [saleLine({ lineId: 'x', unitPriceCents: 3, quantity: 1, vatRate: 20 })],
      note: '',
      discountCents: 0,
    })
    const ten = calculateOrderSummary({
      lines: [saleLine({ lineId: 'y', unitPriceCents: 3, quantity: 1, vatRate: 10 })],
      note: '',
      discountCents: 0,
    })

    // 3 * 20 / 120 = 0,5 => kaufmännisch 1 Cent.
    expect(twenty.vatGroups).toEqual([
      { vatRate: 20, grossCents: 3, netCents: 2, vatCents: 1 },
    ])
    // 3 * 10 / 110 = 0,2727 => 0 Cent.
    expect(ten.vatGroups).toEqual([
      { vatRate: 10, grossCents: 3, netCents: 3, vatCents: 0 },
    ])
  })

  it('liefert für eine leere Bestellung eine leere Übersicht', () => {
    expect(calculateOrderSummary({ lines: [], note: '', discountCents: 0 })).toEqual({
      itemCount: 0,
      subtotalCents: 0,
      discountCents: 0,
      totalCents: 0,
      lineSummaries: [],
      vatGroups: [],
    })
  })

  it('berechnet prozentuale Rabatte kaufmännisch und feste Rabatte in Cent', () => {
    expect(calculatePercentageDiscount(2870, 10)).toBe(287)
    expect(calculatePercentageDiscount(101, 50)).toBe(51)
    expect(calculatePercentageDiscount(1, 0)).toBe(0)
    expect(calculatePercentageDiscount(450, 20)).toBe(90)

    expect(calculateFixedDiscount(2870, 100)).toBe(100)
    expect(calculateFixedDiscount(2870, 0)).toBe(0)
    expect(calculateFixedDiscount(0, 0)).toBe(0)
  })

  it('weist ungültige Rabatte und Bestellwerte zurück', () => {
    expect(() => calculatePercentageDiscount(0, 10)).toThrow(RangeError)
    expect(() => calculatePercentageDiscount(-1, 10)).toThrow(RangeError)
    expect(() => calculatePercentageDiscount(4.5, 10)).toThrow(RangeError)
    expect(() => calculatePercentageDiscount(100, 100)).toThrow(RangeError)
    expect(() => calculatePercentageDiscount(100, -1)).toThrow(RangeError)
    expect(() => calculatePercentageDiscount(100, 1.5)).toThrow(RangeError)
    expect(() => calculatePercentageDiscount(1, 50)).toThrow(RangeError)

    expect(() => calculateFixedDiscount(2870, 2870)).toThrow(/kleiner/i)
    expect(() => calculateFixedDiscount(2870, 2871)).toThrow(/kleiner/i)
    expect(() => calculateFixedDiscount(2870, -1)).toThrow(RangeError)
    expect(() => calculateFixedDiscount(2870, 1.5)).toThrow(RangeError)
    expect(() => calculateFixedDiscount(0, 1)).toThrow(/kleiner/i)
    expect(() => calculateFixedDiscount(-1, 0)).toThrow(RangeError)
    expect(() => calculateFixedDiscount(2870, Number.MAX_SAFE_INTEGER)).toThrow(/kleiner/i)
  })

  it('weist Rabatt gleich oder größer dem Bestellwert sowie ungültige Entwürfe zurück', () => {
    expect(() => calculateOrderSummary(mainDraft(2870))).toThrow(/kleiner/i)
    expect(() => calculateOrderSummary(mainDraft(2871))).toThrow(/kleiner/i)
    expect(() => calculateOrderSummary(mainDraft(-1))).toThrow(RangeError)
    expect(() => calculateOrderSummary(mainDraft(1.5))).toThrow(RangeError)
    expect(() => calculateOrderSummary({
      lines: [],
      note: '',
      discountCents: 1,
    })).toThrow(/kleiner/i)
    expect(() => calculateOrderSummary({
      lines: [saleLine({ lineId: 'a', unitPriceCents: 100, quantity: 1 })],
      note: 42 as unknown as string,
      discountCents: 0,
    })).toThrow(/Bestellnotiz/i)
    expect(() => calculateOrderSummary({
      lines: mainLines(),
      note: 'x'.repeat(MAX_NOTE_LENGTH + 1),
      discountCents: 0,
    })).toThrow(RangeError)
    expect(() => calculateOrderSummary({
      lines: [saleLine({ lineId: 'a', unitPriceCents: 100, quantity: 1 }), saleLine({ lineId: 'a', unitPriceCents: 50, quantity: 1 })],
      note: '',
      discountCents: 0,
    })).toThrow(/mehrfach/i)
  })

  it('rechnet große Zwischenwerte sicher mit BigInt', () => {
    const lines = [
      saleLine({
        lineId: 'gross-10',
        unitPriceCents: 3_000_000_000_000_000,
        quantity: 1,
        vatRate: 10,
      }),
      saleLine({
        lineId: 'gross-20',
        unitPriceCents: 4_000_000_000_000_000,
        quantity: 1,
        vatRate: 20,
      }),
    ]
    const summary = calculateOrderSummary({
      lines,
      note: '',
      discountCents: 3_500_000_000_000_000,
    })

    expect(summary.subtotalCents).toBe(7_000_000_000_000_000)
    expect(summary.totalCents).toBe(3_500_000_000_000_000)
    expect(summary.lineSummaries).toEqual([
      {
        lineId: 'gross-10',
        grossCents: 3_000_000_000_000_000,
        discountCents: 1_500_000_000_000_000,
        totalCents: 1_500_000_000_000_000,
      },
      {
        lineId: 'gross-20',
        grossCents: 4_000_000_000_000_000,
        discountCents: 2_000_000_000_000_000,
        totalCents: 2_000_000_000_000_000,
      },
    ])
    expect(summary.vatGroups).toEqual([
      {
        vatRate: 10,
        grossCents: 1_500_000_000_000_000,
        netCents: 1_363_636_363_636_364,
        vatCents: 136_363_636_363_636,
      },
      {
        vatRate: 20,
        grossCents: 2_000_000_000_000_000,
        netCents: 1_666_666_666_666_667,
        vatCents: 333_333_333_333_333,
      },
    ])
  })

  it('weist unsichere Summen und Zwischenwerte zurück', () => {
    expect(() => calculateOrderSummary({
      lines: [saleLine({
        lineId: 'x',
        unitPriceCents: Number.MAX_SAFE_INTEGER,
        quantity: 2,
      })],
      note: '',
      discountCents: 0,
    })).toThrow(RangeError)
    expect(() => calculateOrderSummary({
      lines: [
        saleLine({ lineId: 'a', unitPriceCents: 5_000_000_000_000_000, quantity: 1 }),
        saleLine({ lineId: 'b', unitPriceCents: 5_000_000_000_000_000, quantity: 1 }),
      ],
      note: '',
      discountCents: 0,
    })).toThrow(/Gesamtbetrag/i)
  })
})

describe('Zahlungsprüfung', () => {
  const total = 2770

  it('akzeptiert Barzahlung mit und ohne Wechselgeld', () => {
    expect(validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: total, confirmed: true },
    ], total)).toEqual({
      totalCents: total,
      paidCents: total,
      cashCents: total,
      cardCents: 0,
      changeCents: 0,
    })

    expect(validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: 5000, confirmed: true },
    ], total)).toEqual({
      totalCents: total,
      paidCents: total,
      cashCents: total,
      cardCents: 0,
      changeCents: 2230,
    })
  })

  it('akzeptiert bestätigte Kartenzahlung mit exaktem Betrag', () => {
    expect(validatePayments([
      { method: 'card', amountCents: total, tenderedCents: total, confirmed: true },
    ], total)).toEqual({
      totalCents: total,
      paidCents: total,
      cashCents: 0,
      cardCents: total,
      changeCents: 0,
    })
  })

  it('akzeptiert geteilte Bar- und Kartenzahlung mit Wechselgeld nur aus Bar', () => {
    expect(validatePayments(splitPayments(), total)).toEqual({
      totalCents: total,
      paidCents: total,
      cashCents: 1000,
      cardCents: 1770,
      changeCents: 1000,
    })
  })

  it('verlangt bestätigte Karte und gleichen gegebenen Betrag', () => {
    expect(() => validatePayments([
      { method: 'card', amountCents: total, tenderedCents: total, confirmed: false },
    ], total)).toThrow(/bestätigt/i)
    expect(() => validatePayments([
      { method: 'card', amountCents: total, tenderedCents: total + 1, confirmed: true },
    ], total)).toThrow(/entsprechen/i)
  })

  it('verlangt beim Baranteil mindestens den Anteil', () => {
    expect(() => validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: total - 1, confirmed: true },
    ], total)).toThrow(/mindestens/i)
  })

  it('verlangt exakte Deckung der Gesamtsumme', () => {
    expect(() => validatePayments([], total)).toThrow(/Keine Zahlung/i)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total - 1, tenderedCents: 5000, confirmed: true },
    ], total)).toThrow(/exakt decken/i)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total + 1, tenderedCents: total + 1, confirmed: true },
    ], total)).toThrow(/exakt decken/i)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total - 2, tenderedCents: total - 2, confirmed: true },
      { method: 'card', amountCents: 1, tenderedCents: 1, confirmed: true },
    ], total)).toThrow(/exakt decken/i)
  })

  it('erlaubt höchstens einen Bar- und einen Kartenanteil', () => {
    expect(() => validatePayments([
      { method: 'cash', amountCents: 1000, tenderedCents: 1000, confirmed: true },
      { method: 'cash', amountCents: 1770, tenderedCents: 1770, confirmed: true },
    ], total)).toThrow(/Baranteil/i)
    expect(() => validatePayments([
      { method: 'card', amountCents: 1000, tenderedCents: 1000, confirmed: true },
      { method: 'card', amountCents: 1770, tenderedCents: 1770, confirmed: true },
    ], total)).toThrow(/Kartenanteil/i)
  })

  it('weist ungültige Zahlungsarten, Beträge, Bestätigungen und Summen zurück', () => {
    expect(() => validatePayments([
      { method: 'voucher' as unknown as Payment['method'], amountCents: total, tenderedCents: total, confirmed: true },
    ], total)).toThrow(/Zahlungsart/i)
    expect(() => validatePayments([
      { method: 'cash', amountCents: 0, tenderedCents: 0, confirmed: true },
    ], total)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: -10, tenderedCents: 0, confirmed: true },
    ], total)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: 10.5, tenderedCents: 20, confirmed: true },
    ], total)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: Number.MAX_SAFE_INTEGER + 1, tenderedCents: Number.MAX_SAFE_INTEGER + 1, confirmed: true },
    ], total)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: 100, tenderedCents: -1, confirmed: true },
    ], total)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: 100, tenderedCents: 100.5, confirmed: true },
    ], total)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: total, confirmed: 'ja' as unknown as boolean },
    ], total)).toThrow(/Bestätigung/i)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: total, confirmed: true },
    ], 0)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: total, confirmed: true },
    ], -1)).toThrow(RangeError)
    expect(() => validatePayments([
      { method: 'cash', amountCents: total, tenderedCents: total, confirmed: true },
    ], 4.5)).toThrow(RangeError)
  })
})

describe('Bestellentwurf, geparkte Bestellung und Verkaufs-Snapshot', () => {
  it('erstellt und validiert einen tief kopierten Bestellentwurf', () => {
    const source = mainLines()
    const draft = createOrderDraft(source, 'Abholung', 100)

    expect(draft.note).toBe('Abholung')
    expect(draft.discountCents).toBe(100)
    expect(draft.lines).toEqual(source)
    expect(draft.lines).not.toBe(source)
    expect(draft.lines[0].extras[0]).not.toBe(source[0].extras[0])
    source[0].extras[0].priceCents = 999
    expect(draft.lines[0].extras[0].priceCents).toBe(100)
    expect(() => createOrderDraft(mainLines(), '', 2870)).toThrow(/kleiner/i)
  })

  it('erstellt eine geprüfte, unabhängige geparkte Bestellung', () => {
    const draft = mainDraft(100)
    const parked = createParkedOrder(draft, 'park-1', 'Tisch 4')

    expect(parked.id).toBe('park-1')
    expect(parked.name).toBe('Tisch 4')
    expect(parked.note).toBe('Abholung 12:30')
    expect(parked.discountCents).toBe(100)
    expect(parked.lines).toEqual(draft.lines)
    expect(parked.lines).not.toBe(draft.lines)
    expect(parked.lines[0]).not.toBe(draft.lines[0])
    expect(parked.lines[0].extras[0]).not.toBe(draft.lines[0].extras[0])
    expect(parked.lines[0].extras[0].priceCents).toBe(100)

    draft.lines[0].quantity = 99
    draft.lines[0].extras[0].priceCents = 999
    draft.note = 'Geändert'
    expect(parked.lines[0].quantity).toBe(2)
    expect(parked.lines[0].extras[0].priceCents).toBe(100)
    expect(parked.note).toBe('Abholung 12:30')

    expect(() => createParkedOrder(mainDraft(), ' ', 'Tisch')).toThrow(/Bestell-ID/i)
    expect(() => createParkedOrder(mainDraft(), 'park-2', '  ')).toThrow(/Name/i)
    expect(() => createParkedOrder(
      mainDraft(),
      'park-3',
      'x'.repeat(MAX_ORDER_NAME_LENGTH + 1),
    )).toThrow(RangeError)
    expect(() => createParkedOrder(mainDraft(2870), 'park-4', 'Tisch')).toThrow(/kleiner/i)
  })

  it('erstellt einen tief unveränderlichen Verkaufs-Snapshot mit Zahlungen', () => {
    const draft = mainDraft(100)
    const payments = splitPayments()
    const request = createSaleRequest(draft, 'req-1', payments, 'park-1')

    expect(request.requestId).toBe('req-1')
    expect(request.note).toBe('Abholung 12:30')
    expect(request.discountCents).toBe(100)
    expect(request.parkedOrderId).toBe('park-1')
    expect(request.lines).toEqual(draft.lines)
    expect(request.lines).not.toBe(draft.lines)
    expect(request.lines[0]).not.toBe(draft.lines[0])
    expect(request.lines[0].extras).not.toBe(draft.lines[0].extras)
    expect(request.lines[0].extras[0]).not.toBe(draft.lines[0].extras[0])
    expect(request.payments).toEqual(payments)
    expect(request.payments).not.toBe(payments)
    expect(request.payments[0]).not.toBe(payments[0])

    expect(Object.isFrozen(request)).toBe(true)
    expect(Object.isFrozen(request.lines)).toBe(true)
    expect(Object.isFrozen(request.lines[0])).toBe(true)
    expect(Object.isFrozen(request.lines[0].extras)).toBe(true)
    expect(Object.isFrozen(request.lines[0].extras[0])).toBe(true)
    expect(Object.isFrozen(request.payments)).toBe(true)
    expect(Object.isFrozen(request.payments[0])).toBe(true)

    draft.lines[0].extras[0].priceCents = 999
    draft.lines[0].quantity = 99
    draft.note = 'Geändert'
    draft.discountCents = 0
    payments[0].amountCents = 1
    payments[0].tenderedCents = 1

    expect(request.lines[0].extras[0].priceCents).toBe(100)
    expect(request.lines[0].quantity).toBe(2)
    expect(request.note).toBe('Abholung 12:30')
    expect(request.discountCents).toBe(100)
    expect(request.payments[0].amountCents).toBe(1000)
    expect(request.payments[0].tenderedCents).toBe(2000)
    expect(() => {
      request.lines[0].quantity = 5
    }).toThrow(TypeError)
  })

  it('prüft Zahlungen gegen die Gesamtsumme inklusive Rabatt', () => {
    const draft = mainDraft(100)
    const request = createSaleRequest(draft, 'req-card', [
      { method: 'card', amountCents: 2770, tenderedCents: 2770, confirmed: true },
    ])
    expect(request.payments).toHaveLength(1)
    expect('parkedOrderId' in request).toBe(false)

    expect(() => createSaleRequest(draft, 'req-under', [
      { method: 'cash', amountCents: 1000, tenderedCents: 2000, confirmed: true },
    ])).toThrow(/exakt decken/i)
    expect(() => createSaleRequest(draft, 'req-unconfirmed', [
      { method: 'card', amountCents: 2770, tenderedCents: 2770, confirmed: false },
    ])).toThrow(/bestätigt/i)
    expect(() => createSaleRequest(draft, 'req-empty-park', [
      { method: 'cash', amountCents: 2770, tenderedCents: 2770, confirmed: true },
    ], ' ')).toThrow(/Bestell-ID/i)
    const callWithoutPayments = createSaleRequest as unknown as (
      order: OrderDraft,
      id: string,
    ) => ReturnType<typeof createSaleRequest>
    expect(() => callWithoutPayments(draft, 'req-no-pay')).toThrow(/Zahlungsangaben/i)
  })

  it('behält die bisherige Bar-Schnittstelle ohne explizite Zahlungen bei', () => {
    const lines = mainLines()
    const request = createSaleRequest(lines, 'req-legacy')

    expect(request.requestId).toBe('req-legacy')
    expect(request.note).toBe('')
    expect(request.discountCents).toBe(0)
    expect(request.payments).toEqual([{
      method: 'cash',
      amountCents: 2870,
      tenderedCents: 2870,
      confirmed: true,
    }])
    expect(request.lines).not.toBe(lines)
    expect(Object.isFrozen(request)).toBe(true)
  })

  it('erstellt ein unveränderliches Verkaufsergebnis mit korrektem Wechselgeld', () => {
    const request = createSaleRequest(mainDraft(100), 'req-result', splitPayments())
    const result = createSaleResult(request, 7)

    expect(result).toEqual({
      requestId: 'req-result',
      saleId: 7,
      totalCents: 2770,
      changeCents: 1000,
    })
    expect(Object.isFrozen(result)).toBe(true)
    expect(() => createSaleResult(request, 0)).toThrow(RangeError)
    expect(() => createSaleResult(request, -1)).toThrow(RangeError)
    expect(() => createSaleResult(request, 1.5)).toThrow(RangeError)
  })
})
