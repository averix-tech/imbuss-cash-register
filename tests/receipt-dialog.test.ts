// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import ReceiptDialog from '../app/components/receipts/ReceiptDialog.vue'
import SpecialReceiptDialog from '../app/components/receipts/SpecialReceiptDialog.vue'
import {
  automaticJobs, receiptRows, buildReceipt, formatReceiptTime, formatVatRate, normalizeReceiptReference, type ReceiptMode, type StoredSaleLine,
} from '../app/components/receipts/receipt'
import type { SaleRecord } from '../app/components/register/types'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const business = { name: 'Imbuss am Markt', address: 'Marktplatz 1\n1010 Wien', registerId: 'K1' }

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ').replace(/\s+/g, ' ')
}

// Gespeicherte Beträge weichen absichtlich von Einzelpreis × Menge ab, damit
// eine Neuberechnung auffallen würde.
const storedLines: StoredSaleLine[] = [
  {
    lineId: 'l-1', productId: 'kornspitz', name: 'Kornspitz', unitPriceCents: 150, quantity: 2,
    extras: [], note: '', vatRate: 4.9, grossCents: 300, discountCents: 30, discountedGrossCents: 270,
  },
  {
    lineId: 'l-2', productId: 'duerum', name: 'Dürüm', unitPriceCents: 750, quantity: 1,
    extras: [{ id: 'x-scharf', name: 'Scharf', priceCents: 0 }, { id: 'x-kaese', name: 'Extra Käse', priceCents: 100 }],
    note: 'ohne Zwiebel', vatRate: 10, grossCents: 850, discountCents: 85, discountedGrossCents: 765,
  },
  {
    lineId: 'l-3', productId: 'cola', name: 'Cola 0,5 l', unitPriceCents: 350, quantity: 1,
    extras: [], note: '', vatRate: 20, grossCents: 350, discountCents: 35, discountedGrossCents: 315,
  },
]

function sale(overrides: Partial<SaleRecord> = {}): SaleRecord {
  return {
    saleId: 41,
    requestId: 'req-41',
    createdAt: '2026-12-19T11:30:05.000Z',
    lines: storedLines,
    note: 'Abholung 12:45',
    discountCents: 150,
    payments: [
      { method: 'cash', amountCents: 850, tenderedCents: 2000, confirmed: true, changeCents: 1150 } as SaleRecord['payments'][number],
      { method: 'card', amountCents: 500, tenderedCents: 500, confirmed: true },
    ],
    totalCents: 1350,
    changeCents: 1150,
    vatBreakdown: [
      { vatRate: 4.9, grossCents: 270, netCents: 257, vatCents: 13 },
      { vatRate: 10, grossCents: 765, netCents: 695, vatCents: 70 },
      { vatRate: 20, grossCents: 315, netCents: 263, vatCents: 52 },
    ],
    isReversal: false,
    isReversed: false,
    reversalReason: null,
    reversedBySaleId: null,
    ...overrides,
  }
}

function reversalSale(): SaleRecord {
  return sale({
    saleId: 44,
    createdAt: '2026-12-19T12:05:00.000Z',
    note: '',
    lines: storedLines.map(line => ({
      ...line,
      grossCents: -(line.grossCents ?? 0),
      discountCents: -(line.discountCents ?? 0),
      discountedGrossCents: -(line.discountedGrossCents ?? 0),
    })),
    discountCents: -150,
    totalCents: -1350,
    changeCents: -1150,
    payments: [
      { method: 'cash', amountCents: -850, tenderedCents: -2000, confirmed: true },
      { method: 'card', amountCents: -500, tenderedCents: -500, confirmed: false },
    ],
    vatBreakdown: [
      { vatRate: 4.9, grossCents: -270, netCents: -257, vatCents: -13 },
      { vatRate: 10, grossCents: -765, netCents: -695, vatCents: -70 },
      { vatRate: 20, grossCents: -315, netCents: -263, vatCents: -52 },
    ],
    isReversal: true,
    reversalOfSaleId: 41,
    reversalReason: 'Kunde hat storniert',
  })
}

function mountReceipt(props: { sale: SaleRecord, mode: ReceiptMode }) {
  return mount(ReceiptDialog, {
    props: { business, ...props },
    global: { stubs: { teleport: true } },
  })
}

it('formatiert Wiener Zeit und österreichische Steuersätze', () => {
  expect(formatReceiptTime('2026-12-19T11:30:05.000Z')).toBe('19.12.2026, 12:30:05')
  expect(formatReceiptTime('2026-07-01T22:15:00.000Z')).toBe('02.07.2026, 00:15:00')
  expect(formatVatRate(4.9)).toBe('4,9 %')
  expect(formatVatRate(20)).toBe('20 %')
})

it('übernimmt gespeicherte Beträge ohne Neuberechnung', () => {
  const model = buildReceipt(sale(), 'original')
  expect(model.lines.map(line => line.amountCents)).toEqual([300, 850, 350])
  expect(model.subtotalCents).toBe(1500)
  expect(model.subtotalCents - model.discountCents).toBe(model.totalCents)
  expect(model.cashCents + model.cardCents).toBe(model.totalCents)
  expect(model.tenderedCents).toBe(2000)
  expect(model.changeCents).toBe(1150)
  expect(model.vatBreakdown.map(group => group.vatRate)).toEqual([20, 10, 4.9])

  // Eine abweichend gespeicherte Positionssumme wird übernommen, nicht ersetzt.
  const odd = buildReceipt(sale({ lines: [{ ...storedLines[0]!, grossCents: 299 }] }), 'copy')
  expect(odd.lines[0]!.amountCents).toBe(299)

  // Ältere Datensätze ohne Positionsbetrag nutzen nur gespeicherte Preise.
  const legacyLine: StoredSaleLine = { ...storedLines[1]! }
  delete legacyLine.grossCents
  expect(buildReceipt(sale({ lines: [legacyLine] }), 'copy').lines[0]!.amountCents).toBe(850)
  expect(buildReceipt(sale({ lines: [legacyLine], isReversal: true }), 'copy').lines[0]!.amountCents).toBe(-850)
})

it('zeigt den Originalbeleg mit Betriebsdaten, Split, Rabatt und USt inkl. 4,9 %', () => {
  const wrapper = mountReceipt({ sale: sale(), mode: 'original' })
  const paper = wrapper.get('.receipt-paper')
  const text = normalize(paper.text())

  expect(text).toContain('DEMO – KEIN FISKALBELEG')
  expect(paper.findAll('.receipt-demo')).toHaveLength(2)
  expect(text).not.toContain('KOPIE')
  expect(text).toContain('Imbuss am Markt')
  expect(text).toContain('Marktplatz 1')
  expect(text).toContain('1010 Wien')
  expect(text).toContain('Kasse: K1')
  expect(normalize(paper.get('.receipt-meta').text())).toContain('Beleg Nr.41')
  expect(text).toContain('19.12.2026, 12:30:05')

  expect(text).toContain('2 × € 1,50')
  expect(text).toContain('Kornspitz€ 3,00')
  expect(text).toContain('USt 4,9 %')
  expect(text).toContain('+ Scharf (kostenlos je Stk.)')
  expect(text).toContain('+ Extra Käse (+€ 1,00 je Stk.)')
  expect(text).toContain('Hinweis: ohne Zwiebel')
  expect(text).toContain('Zwischensumme€ 15,00')
  expect(normalize(paper.get('.receipt-discount').text())).toBe('Rabatt-€ 1,50')
  expect(normalize(paper.get('.receipt-total').text())).toBe('GESAMT€ 13,50')

  expect(normalize(paper.get('.receipt-pay-cash').text())).toBe('Bar€ 8,50')
  expect(normalize(paper.get('.receipt-pay-card').text())).toBe('Karte/Bankomat€ 5,00')
  expect(normalize(paper.get('.receipt-tendered').text())).toBe('Gegeben€ 20,00')
  expect(normalize(paper.get('.receipt-change').text())).toBe('Rückgeld€ 11,50')

  const reduced = normalize(paper.get('.receipt-vat tr[data-rate="4.9"]').text())
  expect(reduced).toBe('4,9 %€ 2,57€ 0,13€ 2,70')
  expect(normalize(paper.get('.receipt-vat tr[data-rate="20"]').text())).toBe('20 %€ 2,63€ 0,52€ 3,15')
  expect(text).toContain('Notiz: Abholung 12:45')
})

it('kennzeichnet Nachdrucke deutlich als KOPIE und bleibt Demo', () => {
  const wrapper = mountReceipt({ sale: sale(), mode: 'copy' })
  const paper = wrapper.get('.receipt-paper')
  expect(paper.findAll('.receipt-copy')).toHaveLength(2)
  expect(paper.text()).toContain('KOPIE')
  expect(paper.text()).toContain('DEMO – KEIN FISKALBELEG')
  expect(wrapper.get('.receipt-print-button').text()).toContain('Kopie drucken')
})

it('zeigt Stornobelege mit eigener Nummer, Originalverweis, Grund und negativem Vorzeichen', () => {
  const wrapper = mountReceipt({ sale: reversalSale(), mode: 'copy' })
  const paper = wrapper.get('.receipt-paper')
  const text = normalize(paper.text())

  expect(wrapper.get('#receipt-dialog-title').text()).toBe('Stornobeleg Nr. 44')
  expect(normalize(paper.get('.receipt-meta').text())).toContain('Stornobeleg Nr.44')
  expect(paper.get('.receipt-original-ref').text()).toBe('41')
  expect(normalize(paper.get('.receipt-reason').text())).toBe('GrundKunde hat storniert')
  expect(text).toContain('STORNO – GEGENBUCHUNG')
  expect(text).toContain('KOPIE')
  expect(text).toContain('-2 × € 1,50')
  expect(text).toContain('Kornspitz-€ 3,00')
  expect(normalize(paper.get('.receipt-discount').text())).toBe('Rabatt€ 1,50')
  expect(normalize(paper.get('.receipt-total').text())).toBe('STORNO GESAMT-€ 13,50')
  expect(normalize(paper.get('.receipt-pay-cash').text())).toBe('Bar ausgezahlt-€ 8,50')
  expect(normalize(paper.get('.receipt-pay-card').text())).toBe('Karte (Erstattung am Terminal)-€ 5,00')
  expect(paper.find('.receipt-tendered').exists()).toBe(false)
  expect(paper.find('.receipt-change').exists()).toBe(false)
  expect(normalize(paper.get('.receipt-vat tr[data-rate="4.9"]').text())).toBe('4,9 %-€ 2,57-€ 0,13-€ 2,70')
})

it('druckt Küchenbons mit Mengen, Extras und allen Hinweisen, aber ohne Preise oder Zahlung', () => {
  const wrapper = mountReceipt({ sale: sale(), mode: 'kitchen' })
  const paper = wrapper.get('.receipt-paper')
  const text = normalize(paper.text())

  expect(wrapper.get('#receipt-dialog-title').text()).toBe('Küchenbon Nr. 41')
  expect(text).toContain('KÜCHENBON')
  expect(text).toContain('Nr. 41')
  const items = paper.findAll('.receipt-kitchen-item').map(item => normalize(item.text()))
  expect(items).toEqual(['2×Kornspitz', '1×Dürüm', '1×Cola 0,5 l'])
  expect(text).toContain('+ Scharf')
  expect(text).toContain('+ Extra Käse')
  expect(text).toContain('Hinweis: ohne Zwiebel')
  expect(text).toContain('Bestellung: Abholung 12:45')
  expect(text).toContain('3 Positionen · 2 Hinweise')
  expect(text).not.toMatch(/€|Bar|Karte|USt|GESAMT|Rückgeld|KOPIE|NACHDRUCK/)
  expect(wrapper.find('.receipt-kitchen-reprint').exists()).toBe(false)
  expect(wrapper.get('.receipt-eyebrow').text()).toBe('Küche')
  expect(wrapper.get('.receipt-print-button').text()).toBe('Küchenbon drucken')

  const storno = mountReceipt({ sale: reversalSale(), mode: 'kitchen' })
  expect(normalize(storno.get('.receipt-paper').text())).toContain('STORNO zu Nr. 41 – NICHT ZUBEREITEN')
})

it('druckt nur über window.print und löst keine weitere Buchung aus', async () => {
  const print = vi.spyOn(window, 'print').mockImplementation(() => {})
  const wrapper = mountReceipt({ sale: sale(), mode: 'copy' })

  await wrapper.get('.receipt-print-button').trigger('click')
  await wrapper.get('.receipt-printed-button').trigger('click')
  await wrapper.get('.receipt-print-button').trigger('click')
  await wrapper.get('.receipt-printed-button').trigger('click')
  expect(print).toHaveBeenCalledTimes(2)
  expect(Object.keys(wrapper.emitted())).not.toContain('close')
  expect(wrapper.emitted('close')).toBeUndefined()
  expect(wrapper.find('.receipt-error').exists()).toBe(false)

  print.mockImplementation(() => { throw new Error('kein Drucker') })
  await wrapper.get('.receipt-print-button').trigger('click')
  expect(wrapper.get('.receipt-error').text()).toContain('Drucken ist auf diesem Gerät gerade nicht möglich')
  expect(wrapper.get('.receipt-error').text()).toContain('Verkauf ist gespeichert')
  expect(wrapper.get('.receipt-print-button').text()).toContain('Erneut drucken')

  await wrapper.get('.receipt-secondary').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toHaveLength(2)
})

it('wertet den Systemdruckdialog nicht als Ausdruck und verlangt eine Antwort vor dem Schließen', async () => {
  vi.spyOn(window, 'print').mockImplementation(() => {})
  const wrapper = mountReceipt({ sale: sale(), mode: 'original' })
  await wrapper.get('.receipt-print-button').trigger('click')
  expect(wrapper.emitted('printed')).toBeUndefined()
  expect(wrapper.get('.receipt-print-check').text()).toContain('vollständig und lesbar')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.get('.receipt-icon-button').attributes('disabled')).toBeDefined()
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.get('.receipt-not-printed').trigger('click')
  expect(wrapper.emitted('printed')).toBeUndefined()
  expect(wrapper.get('.receipt-error').text()).toContain('Drucker prüfen')
  expect(wrapper.get('.receipt-error').text()).toContain('Verkauf ist gespeichert')
  expect(wrapper.get('.receipt-print-button').text()).toContain('Erneut drucken')

  await wrapper.get('.receipt-print-button').trigger('click')
  expect(wrapper.find('.receipt-error').exists()).toBe(false)
  await wrapper.get('.receipt-printed-button').trigger('click')
  expect(wrapper.emitted('printed')).toHaveLength(1)
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toHaveLength(1)
})

it('meldet fehlende Druckfunktion mit Hinweis auf Nachdruck statt Erfolg', async () => {
  const original = window.print
  // Einige WebViews bieten kein window.print an.
  Object.defineProperty(window, 'print', { value: undefined, configurable: true, writable: true })
  try {
    const wrapper = mountReceipt({ sale: sale(), mode: 'original' })
    await wrapper.get('.receipt-print-button').trigger('click')
    expect(wrapper.emitted('printed')).toBeUndefined()
    expect(wrapper.find('.receipt-printed-button').exists()).toBe(false)
    const message = wrapper.get('.receipt-error').text()
    expect(message).toContain('Druckfunktion auf diesem Gerät nicht verfügbar')
    expect(message).toContain('Verkauf ist gespeichert')
    expect(message).toContain('Kopie nachdrucken')
  } finally {
    Object.defineProperty(window, 'print', { value: original, configurable: true, writable: true })
  }
})

it('isoliert den Druckbereich und blendet Bedienelemente beim Druck aus', () => {
  const wrapper = mountReceipt({ sale: sale(), mode: 'original' })
  expect(wrapper.get('.receipt-backdrop').classes()).toContain('receipt-print-host')
  expect(wrapper.get('.receipt-dialog-head').classes()).toContain('receipt-screen-only')
  expect(wrapper.get('.receipt-dialog-actions').classes()).toContain('receipt-screen-only')
  expect(wrapper.get('.receipt-paper').attributes('data-mode')).toBe('original')
})

it('teleportiert den Beleg direkt unter body, damit der Druck alles andere ausblendet', () => {
  const wrapper = mount(ReceiptDialog, {
    props: { business, sale: sale(), mode: 'copy' },
    attachTo: document.body,
  })
  const host = document.body.querySelector(':scope > .receipt-print-host')
  expect(host).not.toBeNull()
  expect(host?.textContent).toContain('KOPIE')
  wrapper.unmount()
  expect(document.body.querySelector('.receipt-print-host')).toBeNull()
})

it('entfernt Bidi-Steuerzeichen aus gespeicherten Texten', () => {
  const wrapper = mountReceipt({
    sale: sale({ lines: [{ ...storedLines[0]!, name: 'Korn‮spitz' }], note: '‮Hallo' }),
    mode: 'original',
  })
  const text = wrapper.get('.receipt-paper').text()
  expect(text).toContain('Kornspitz')
  expect(text).not.toMatch(/‮/)
})

it('kennzeichnet Küchenbon-Nachdrucke aus dem Verlauf oben und unten deutlich', () => {
  const wrapper = mountReceipt({ sale: sale(), mode: 'kitchen-copy' })
  const paper = wrapper.get('.receipt-paper')
  const text = normalize(paper.text())

  expect(wrapper.get('#receipt-dialog-title').text()).toBe('Küchenbon Nr. 41 – Nachdruck')
  expect(wrapper.get('.receipt-eyebrow').text()).toBe('Küche · Nachdruck')
  expect(paper.findAll('.receipt-kitchen-reprint').map(flag => flag.text())).toEqual(['NACHDRUCK', 'NACHDRUCK'])
  expect(text).toContain('Bereits bestellt – keine neue Bestellung')
  expect(paper.attributes('data-mode')).toBe('kitchen-copy')
  expect(wrapper.get('.receipt-print-button').text()).toBe('Nachdruck drucken')
  // Inhalt bleibt ein Küchenbon ohne Preise.
  expect(paper.findAll('.receipt-kitchen-item')).toHaveLength(3)
  expect(text).not.toMatch(/€|USt|GESAMT|KOPIE/)
})

it('behält beim Küchenbon-Nachdruck die Warnungen für stornierte Verkäufe und Stornobelege', () => {
  const reversed = mountReceipt({ sale: sale({ isReversed: true, reversedBySaleId: 44 }), mode: 'kitchen-copy' })
  const reversedText = normalize(reversed.get('.receipt-paper').text())
  expect(reversedText).toContain('STORNIERT – NICHT ZUBEREITEN')
  expect(reversedText).toContain('NACHDRUCK')

  const storno = mountReceipt({ sale: reversalSale(), mode: 'kitchen-copy' })
  const stornoText = normalize(storno.get('.receipt-paper').text())
  expect(stornoText).toContain('STORNO zu Nr. 41 – NICHT ZUBEREITEN')
  expect(stornoText).toContain('NACHDRUCK')

  const first = mountReceipt({ sale: sale({ isReversed: true, reversedBySaleId: 44 }), mode: 'kitchen' })
  expect(normalize(first.get('.receipt-paper').text())).toContain('STORNIERT – NICHT ZUBEREITEN')
  expect(first.find('.receipt-kitchen-reprint').exists()).toBe(false)
})

it('meldet beim Küchenbon-Nachdruck kein gedrucktes Original', async () => {
  vi.spyOn(window, 'print').mockImplementation(() => {})
  for (const mode of ['kitchen', 'kitchen-copy', 'copy'] as const) {
    const wrapper = mountReceipt({ sale: sale(), mode })
    await wrapper.get('.receipt-print-button').trigger('click')
    await wrapper.get('.receipt-printed-button').trigger('click')
    expect(wrapper.emitted('printed')).toBeUndefined()
  }
  const original = mountReceipt({ sale: sale(), mode: 'original' })
  await original.get('.receipt-print-button').trigger('click')
  await original.get('.receipt-printed-button').trigger('click')
  expect(original.emitted('printed')).toHaveLength(1)
})

it('zeigt lange Betriebsdaten, Kassennummern und Küchentexte vollständig und umbruchfähig', () => {
  const longName = 'WienerWuerstelstandSpezialitaetenManufakturAmHauptplatz'
  const longAddress = 'Hauptplatzpromenadenunterführungsdurchgang 123456789/Stiege7/Tür12, 1010 Wien'
  const longRegister = 'KASSE-HAUPTPLATZ-NORDEINGANG-1'
  const longItem = 'KäsekrainermitDoppeltSenfundKetchupohneZwiebelGroßportion'
  const wrapper = mount(ReceiptDialog, {
    props: {
      business: { name: longName, address: longAddress, registerId: longRegister },
      sale: sale({ lines: [{ ...storedLines[1]!, name: longItem, note: 'BitteGanzBesondersKnusprigUndExtraScharfZubereiten',
        extras: [{ id: 'x', name: 'ExtraportionHausgemachteKnoblauchmayonnaise', priceCents: 100 }] }] }),
      mode: 'original',
    },
    global: { stubs: { teleport: true } },
  })
  const text = normalize(wrapper.get('.receipt-paper').text())
  for (const value of [longName, longAddress, `Kasse: ${longRegister}`, longItem]) expect(text).toContain(value)

  const kitchen = mount(ReceiptDialog, {
    props: { business: { name: longName, address: longAddress, registerId: longRegister },
      sale: sale({ lines: [{ ...storedLines[1]!, name: longItem }] }), mode: 'kitchen-copy' },
    global: { stubs: { teleport: true } },
  })
  expect(normalize(kitchen.get('.receipt-paper').text())).toContain(`Kasse ${longRegister}`)
  expect(normalize(kitchen.get('.receipt-kitchen-item').text())).toBe(`1×${longItem}`)
})

it('normalisiert Belegreferenzen aus Bericht und CSV auf die Nummer', () => {
  expect(normalizeReceiptReference('V-1')).toBe('1')
  expect(normalizeReceiptReference('s-4')).toBe('4')
  expect(normalizeReceiptReference(' Nr. 12 ')).toBe('12')
  expect(normalizeReceiptReference('')).toBe('')
  for (const value of ['V-', 'X-1', '0', 'V-01', '1,5', 'V-1-2']) expect(normalizeReceiptReference(value)).toBeNull()
})

it('weist das Bartrinkgeld auch im Nachdruck getrennt aus', () => {
  const record = sale({
    payments: [{ method: 'cash', amountCents: 1350, tenderedCents: 1400, tipCents: 50, confirmed: true }],
    changeCents: 0,
  })
  const paper = mountReceipt({ sale: record, mode: 'copy' }).get('.receipt-paper')
  expect(normalize(paper.get('.receipt-tip').text())).toContain('€ 0,50')
  expect(normalize(paper.get('.receipt-total').text())).toContain('€ 13,50')
  expect(normalize(paper.text())).toContain('Bar inkl. Trinkgeld€ 14,00')
})

it('erklärt Druckabbruch und Wiederholung ohne neue Buchung', async () => {
  const print = vi.spyOn(window, 'print').mockImplementation(() => {})
  const wrapper = mountReceipt({ sale: sale(), mode: 'original' })
  await wrapper.get('.receipt-print-button').trigger('click')
  const question = wrapper.get('.receipt-print-check').text()
  expect(question).toContain('Liegt der Beleg vollständig')
  expect(question).toContain('Druckdialog abgebrochen')
  await wrapper.get('.receipt-not-printed').trigger('click')
  const message = wrapper.get('.receipt-error').text()
  expect(message).toContain('im Druckdialog den Bondrucker wählen')
  expect(message).toContain('Erneut drucken bucht nichts neu')
  await wrapper.get('.receipt-print-button').trigger('click')
  await wrapper.get('.receipt-printed-button').trigger('click')
  expect(print).toHaveBeenCalledTimes(2)
  expect(wrapper.emitted('printed')).toHaveLength(1)
  expect(Object.keys(wrapper.emitted()).filter(name => !['printed', 'click'].includes(name))).toEqual([])
})

it('fragt beim Nachdruck nach der Kopie und meldet kein Original', async () => {
  vi.spyOn(window, 'print').mockImplementation(() => {})
  const wrapper = mountReceipt({ sale: sale(), mode: 'copy' })
  await wrapper.get('.receipt-print-button').trigger('click')
  expect(wrapper.get('.receipt-print-check').text()).toContain('Liegt die Kopie vollständig')
  await wrapper.get('.receipt-printed-button').trigger('click')
  expect(wrapper.emitted('printed')).toBeUndefined()
})

describe('Sonderbeleg drucken', () => {
  const start = '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-1_2016-03-11T03:57:08_0,00_0,00_0,00_0,00_0,00_4r1iIdZG_82424e8077297aa3_cg8hNU5ihto=_rKThZdYRoO4cyowsAK3KQjmgXg9cA3XmGVnR53EtYloroivDePObBTlGy6XhAOx2d4ZROEMcGI5crmBGLo0mBA=='
  const fiscal = {
    kind: 'start' as const,
    receiptId: 'CASHBOX-DEMO-1-Receipt-ID-1',
    registerId: 'CASHBOX-DEMO-1',
    issuedAt: '2016-03-11T02:57:08.000Z',
    qrPayload: start,
    signatureFailed: false,
  }

  function special() {
    return mount(SpecialReceiptDialog, { props: { fiscal, business }, global: { stubs: { teleport: true } } })
  }

  it('fragt nach dem Papier und erlaubt Wiederholung ohne neuen Beleg', async () => {
    const print = vi.spyOn(window, 'print').mockImplementation(() => {})
    const wrapper = special()
    expect(wrapper.find('.fiscal-qr').exists()).toBe(true)
    await wrapper.get('.receipt-print-button').trigger('click')
    expect(wrapper.get('.receipt-print-check').text()).toContain('Liegt der Startbeleg vollständig und lesbar')
    await wrapper.get('.receipt-not-printed').trigger('click')
    expect(wrapper.get('.receipt-error').text()).toContain('Es entsteht kein neuer Beleg')
    expect(wrapper.get('.receipt-print-button').text()).toBe('Erneut drucken')

    await wrapper.get('.receipt-print-button').trigger('click')
    await wrapper.get('.receipt-printed-button').trigger('click')
    expect(wrapper.find('.receipt-error').exists()).toBe(false)
    expect(wrapper.get('.receipt-print-done').text()).toContain('Ausdruck bestätigt')
    expect(wrapper.get('.receipt-print-button').text()).toBe('Nochmals drucken')
    expect(print).toHaveBeenCalledTimes(2)
    expect(Object.keys(wrapper.emitted()).filter(name => name !== 'click')).toEqual([])
  })

  it('verlangt eine Antwort vor dem Schließen über X oder Escape', async () => {
    vi.spyOn(window, 'print').mockImplementation(() => {})
    const wrapper = special()
    await wrapper.get('.receipt-print-button').trigger('click')
    const close = wrapper.get('.receipt-icon-button')
    expect(close.attributes('disabled')).toBeDefined()
    await close.trigger('click')
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(wrapper.emitted('close')).toBeUndefined()
    await wrapper.get('.receipt-not-printed').trigger('click')
    expect(wrapper.get<HTMLButtonElement>('.receipt-icon-button').element.disabled).toBe(false)
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(wrapper.emitted('close')).toHaveLength(1)
  })

  it('meldet einen Druckfehler mit Wiederholung', async () => {
    vi.spyOn(window, 'print').mockImplementation(() => { throw new Error('kein Drucker') })
    const wrapper = special()
    await wrapper.get('.receipt-print-button').trigger('click')
    expect(wrapper.get('.receipt-error').text()).toContain('Der Beleg bleibt gespeichert')
    expect(wrapper.get('.receipt-print-button').text()).toBe('Erneut drucken')
  })
})

it('liefert lesbare Druckzeilen ohne QR-Nutzdaten und trennt Küche von Preisen', () => {
  const record = { ...sale({ employeeName: 'Özlem' }), business: { ...business, name: 'Ä'.repeat(80) } }
  const rows = receiptRows(record, 'copy')
  for (const row of rows) {
    if (row.type === 'text') expect(row.text.length).toBeLessThanOrEqual(row.double ? 24 : 48)
    if (row.type === 'pair') expect(row.left.length + row.right.length).toBeLessThan(48)
  }
  for (const text of ['KOPIE', 'DEMO', 'Bediener: Özlem', 'Dürüm', 'Extra Käse', 'Rabatt', 'Rückgeld', 'Netto']) {
    expect(JSON.stringify(rows)).toContain(text)
  }
  const kitchen = JSON.stringify(receiptRows(record, 'kitchen-copy'))
  expect(kitchen).toContain('NACHDRUCK')
  expect(kitchen).not.toContain('€')
  expect(kitchen).toContain('ohne Zwiebel')
  expect(() => receiptRows({ ...record, fiscal: {} as NonNullable<SaleRecord['fiscal']> }, 'original')).toThrow('Fiskalbeleg')
})

it('entscheidet pro Beleg und Zahlungsart genau einmal über den automatischen Druck', () => {
  const settings = { keyboard: 'auto', receiptPrint: 'direct' } as const
  expect(automaticJobs(settings, sale())).toEqual(['original'])
  expect(automaticJobs({ ...settings, receiptPrint: 'dialog' }, sale())).toEqual([])
  expect(automaticJobs({ ...settings, automatic: 'never', kitchen: 'always' }, sale())).toEqual(['kitchen'])
  expect(automaticJobs({ ...settings, automatic: 'fromAmount', minCents: 1351 }, sale())).toEqual([])
  expect(automaticJobs({ ...settings, automatic: 'fromAmount', minCents: 1350 }, sale())).toEqual(['original'])
  expect(automaticJobs({ ...settings, automatic: 'byMethod', cash: true, card: true, kitchen: 'always' }, sale())).toEqual(['original', 'kitchen'])
  expect(automaticJobs({ ...settings, automatic: 'byMethod', card: true }, sale({ payments: sale().payments.slice(0, 1) }))).toEqual([])
  expect(automaticJobs({ ...settings, kitchen: 'always' }, sale({ isReversal: true }))).toEqual(['original'])
})
