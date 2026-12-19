// @vitest-environment jsdom
import { enableAutoUnmount, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import ReceiptDialog from '../app/components/receipts/ReceiptDialog.vue'
import { buildReceipt, formatReceiptTime, formatVatRate, type StoredSaleLine } from '../app/components/receipts/receipt'
import type { SaleRecord } from '../app/components/register/types'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const business = { name: 'Imbuss-Bude am Markt', address: 'Marktplatz 1\n1010 Wien', registerId: 'K1' }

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

function mountReceipt(props: { sale: SaleRecord, mode: 'original' | 'copy' | 'kitchen' }) {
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
  expect(text).toContain('Imbuss-Bude am Markt')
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
  expect(text).not.toMatch(/€|Bar|Karte|USt|GESAMT|Rückgeld|KOPIE/)

  const storno = mountReceipt({ sale: reversalSale(), mode: 'kitchen' })
  expect(normalize(storno.get('.receipt-paper').text())).toContain('STORNO zu Nr. 41 – NICHT ZUBEREITEN')
})

it('druckt nur über window.print und löst keine weitere Buchung aus', async () => {
  const print = vi.spyOn(window, 'print').mockImplementation(() => {})
  const wrapper = mountReceipt({ sale: sale(), mode: 'copy' })

  await wrapper.get('.receipt-print-button').trigger('click')
  await wrapper.get('.receipt-print-button').trigger('click')
  expect(print).toHaveBeenCalledTimes(2)
  expect(Object.keys(wrapper.emitted())).not.toContain('close')
  expect(wrapper.emitted('close')).toBeUndefined()
  expect(wrapper.find('.receipt-error').exists()).toBe(false)

  print.mockImplementation(() => { throw new Error('kein Drucker') })
  await wrapper.get('.receipt-print-button').trigger('click')
  expect(wrapper.get('.receipt-error').text()).toContain('Drucken ist auf diesem Gerät gerade nicht möglich')

  await wrapper.get('.receipt-secondary').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toHaveLength(2)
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
