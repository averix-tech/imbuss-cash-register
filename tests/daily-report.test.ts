// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import OperationsDialog from '../app/components/operations/OperationsDialog.vue'
import {
  csvAmount,
  csvText,
  dailyReportCsv,
  reportChecks,
  reportFilename,
  shiftDate,
  viennaDate,
} from '../app/components/operations/operations'
import type { DailyReport, OperationsStorage } from '../app/components/operations/types'

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-12-19T15:00:00.000Z'))
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ').replace(/\s+/g, ' ')
}

function emptyReport(date = '2026-12-19'): DailyReport {
  return {
    date,
    generatedAt: '2026-12-19T19:00:00.000Z',
    sales: { count: 0, amountCents: 0 },
    reversals: { count: 0, amountCents: 0 },
    tipCents: 0, openCardRefundCents: 0, cardRefundsConfirmedCents: 0, confirmedCardRefunds: [],
    revenueCents: 0, depositsCents: 0, withdrawalsCents: 0, cashFlowCents: 0,
    payments: [
      { method: 'cash', salesCents: 0, reversalCents: 0, totalCents: 0 },
      { method: 'card', salesCents: 0, reversalCents: 0, totalCents: 0 },
    ],
    vat: [],
    receipts: [],
    movements: [],
    shifts: [],
    journal: [],
  }
}

/**
 * Tag mit Splitzahlung (V-41: 10,10 bar + 10,00 Karte), Barverkauf V-42 (4,50),
 * Kartenverkauf V-43 (8,90) und Storno S-44 zu V-41.
 * Barverkäufe 14,60; Karte 18,90; Storno bar −10,10, Karte −10,00.
 */
function busyReport(): DailyReport {
  return {
    date: '2026-12-19',
    generatedAt: '2026-12-19T19:00:00.000Z',
    sales: { count: 3, amountCents: 3350 },
    reversals: { count: 1, amountCents: -2010 },
    tipCents: 0, openCardRefundCents: 0, cardRefundsConfirmedCents: 1000,
    confirmedCardRefunds: [{ saleId: 44, amountCents: 1000, confirmedAt: '2026-12-19T12:00:00.000Z' }],
    revenueCents: 1340, depositsCents: 2000, withdrawalsCents: 5000, cashFlowCents: -2550,
    payments: [
      { method: 'cash', salesCents: 1460, reversalCents: -1010, totalCents: 450 },
      { method: 'card', salesCents: 1890, reversalCents: -1000, totalCents: 890 },
    ],
    vat: [
      {
        vatRate: 20,
        sales: { netCents: 967, vatCents: 193, grossCents: 1160 },
        reversals: { netCents: -225, vatCents: -45, grossCents: -270 },
        total: { netCents: 742, vatCents: 148, grossCents: 890 },
      },
      {
        vatRate: 10,
        sales: { netCents: 1864, vatCents: 186, grossCents: 2050 },
        reversals: { netCents: -1455, vatCents: -145, grossCents: -1600 },
        total: { netCents: 409, vatCents: 41, grossCents: 450 },
      },
      {
        vatRate: 4.9,
        sales: { netCents: 133, vatCents: 7, grossCents: 140 },
        reversals: { netCents: -133, vatCents: -7, grossCents: -140 },
        total: { netCents: 0, vatCents: 0, grossCents: 0 },
      },
    ],
    receipts: [
      { shiftId: 2, tipCents: 0, cardRefundConfirmedAt: null, saleId: 41, createdAt: '2026-12-19T11:30:05.000Z', isReversal: false, reversalOfSaleId: null, totalCents: 2010, cashCents: 1010, cardCents: 1000 },
      { shiftId: 2, tipCents: 0, cardRefundConfirmedAt: null, saleId: 42, createdAt: '2026-12-19T11:35:00.000Z', isReversal: false, reversalOfSaleId: null, totalCents: 450, cashCents: 450, cardCents: 0 },
      { shiftId: 2, tipCents: 0, cardRefundConfirmedAt: null, saleId: 43, createdAt: '2026-12-19T11:40:00.000Z', isReversal: false, reversalOfSaleId: null, totalCents: 890, cashCents: 0, cardCents: 890 },
      { shiftId: 2, tipCents: 0, cardRefundConfirmedAt: '2026-12-19T12:00:00.000Z', saleId: 44, createdAt: '2026-12-19T11:42:00.000Z', isReversal: true, reversalOfSaleId: 41, totalCents: -2010, cashCents: -1010, cardCents: -1000 },
    ],
    movements: [
      { movementId: 3, requestId: 'mv-3', shiftId: 2, createdAt: '2026-12-19T13:00:00.000Z', kind: 'withdrawal', amountCents: 5000, reason: 'Bankeinzahlung; "Filiale" Nord' },
      { movementId: 4, requestId: 'mv-4', shiftId: 2, createdAt: '2026-12-19T14:00:00.000Z', kind: 'deposit', amountCents: 2000, reason: '=Münzrollen' },
    ],
    shifts: [{
      openCardRefundCount: 0, openCardRefundCents: 0,
      shiftId: 2, status: 'open', openRequestId: 'begin', closeRequestId: null,
      openedAt: '2026-12-19T06:00:00.000Z', closedAt: null, openingCents: 15000,
      expectedCents: 12450, countedCents: null, differenceCents: null,
      totals: { tipCents: 0, openingCents: 15000, depositCents: 2000, withdrawalCents: 5000,
        cashSalesCents: 1460, cashRefundCents: 1010, expectedCents: 12450 },
      movements: [],
    }],
    journal: [
      { tipCents: 0, entryId: 10, createdAt: '2026-12-19T06:00:00.000Z', kind: 'shift_open', shiftId: 2, saleId: null, movementId: null, amountCents: 15000, cashCents: 0 },
      { tipCents: 0, entryId: 11, createdAt: '2026-12-19T11:30:05.000Z', kind: 'sale', shiftId: 2, saleId: 41, movementId: null, amountCents: 2010, cashCents: 1010 },
      { tipCents: 0, entryId: 12, createdAt: '2026-12-19T11:35:00.000Z', kind: 'sale', shiftId: 2, saleId: 42, movementId: null, amountCents: 450, cashCents: 450 },
      { tipCents: 0, entryId: 13, createdAt: '2026-12-19T11:40:00.000Z', kind: 'sale', shiftId: 2, saleId: 43, movementId: null, amountCents: 890, cashCents: 0 },
      { tipCents: 0, entryId: 14, createdAt: '2026-12-19T11:42:00.000Z', kind: 'reversal', shiftId: 2, saleId: 44, movementId: null, amountCents: -2010, cashCents: -1010 },
      { tipCents: 0, entryId: 15, createdAt: '2026-12-19T12:00:00.000Z', kind: 'card_refund', shiftId: 2, saleId: 44, movementId: null, amountCents: -1000, cashCents: 0 },
      { tipCents: 0, entryId: 16, createdAt: '2026-12-19T13:00:00.000Z', kind: 'withdrawal', shiftId: 2, saleId: null, movementId: 3, amountCents: -5000, cashCents: -5000 },
      { tipCents: 0, entryId: 17, createdAt: '2026-12-19T14:00:00.000Z', kind: 'deposit', shiftId: 2, saleId: null, movementId: 4, amountCents: 2000, cashCents: 2000 },
    ],
  }
}

function reportStorage(report: (date: string) => DailyReport) {
  return {
    getShift: vi.fn(async () => null),
    listShifts: vi.fn(async () => []),
    openShift: vi.fn(),
    cashMovement: vi.fn(),
    closeShift: vi.fn(),
    dailyReport: vi.fn(async (date: string) => report(date)),
    exportCsv: vi.fn(async (filename: string, content: string) => content ? `/Berichte/${filename}` : null),
  } satisfies Partial<Record<keyof OperationsStorage, unknown>> as unknown as OperationsStorage & {
    dailyReport: ReturnType<typeof vi.fn>
    exportCsv: ReturnType<typeof vi.fn>
  }
}

/** Liest eine CSV-Zeile mit Semikolon und RFC-4180-Quoting. */
function parseRow(line: string): string[] {
  const cells: string[] = []
  let cell = ''
  let quoted = false
  for (let i = 0; i < line.length; i++) {
    const c = line[i]!
    if (quoted) {
      if (c === '"' && line[i + 1] === '"') { cell += '"'; i++ }
      else if (c === '"') quoted = false
      else cell += c
    } else if (c === '"') quoted = true
    else if (c === ';') { cells.push(cell); cell = '' }
    else cell += c
  }
  cells.push(cell)
  return cells
}

function toCents(value: string): number {
  const match = /^(-?)(\d+),(\d{2})$/.exec(value)
  if (!match) throw new Error(`Kein Betrag: ${value}`)
  return (match[1] ? -1 : 1) * (Number(match[2]) * 100 + Number(match[3]))
}

/** Zeilen eines CSV-Abschnitts ab der Kopfzeile bis zur Leerzeile. */
function section(csv: string, header: string): string[][] {
  const lines = csv.replace(/^\uFEFF/, '').split('\r\n')
  const start = lines.findIndex(line => line.startsWith(header))
  expect(start).toBeGreaterThanOrEqual(0)
  const rows: string[][] = []
  for (let i = start + 1; i < lines.length && lines[i] !== ''; i++) rows.push(parseRow(lines[i]!))
  return rows
}

it('berechnet Wiener Kalendertage auch um Mitternacht und Sommerzeit', () => {
  expect(viennaDate(new Date('2026-12-19T22:59:59.000Z'))).toBe('2026-12-19')
  expect(viennaDate(new Date('2026-12-19T23:00:00.000Z'))).toBe('2026-12-20')
  expect(viennaDate(new Date('2026-07-01T22:30:00.000Z'))).toBe('2026-07-02')
  expect(shiftDate('2026-03-01', -1)).toBe('2026-02-28')
  expect(shiftDate('2026-12-31', 1)).toBe('2027-01-01')
  expect(reportFilename('2026-12-19')).toBe('tagesbericht-2026-12-19.csv')
})

it('formatiert CSV-Beträge mit Dezimalkomma und maskiert Textfelder', () => {
  expect(csvAmount(0)).toBe('0,00')
  expect(csvAmount(5)).toBe('0,05')
  expect(csvAmount(-1)).toBe('-0,01')
  expect(csvAmount(123456)).toBe('1234,56')
  expect(() => csvAmount(1.5)).toThrow(RangeError)
  expect(csvText('Bank')).toBe('Bank')
  expect(csvText('a;b')).toBe('"a;b"')
  expect(csvText('Er sagte "hallo"')).toBe('"Er sagte ""hallo"""')
  expect(csvText('Zeile1\nZeile2')).toBe('"Zeile1\nZeile2"')
  expect(csvText(' Rand ')).toBe('" Rand "')
  expect(csvText('=SUMME(A1)')).toBe("'=SUMME(A1)")
  expect(csvText('-Bank')).toBe("'-Bank")
  expect(csvText('a‮b')).toBe('ab')
})

it('exportiert den Bericht als UTF-8-CSV mit BOM, Semikolon und CRLF', () => {
  const csv = dailyReportCsv(busyReport())
  expect(csv.startsWith('\uFEFFTagesbericht;2026-12-19\r\n')).toBe(true)
  expect(csv.endsWith('\r\n')).toBe(true)
  expect(csv).toContain('Erstellt;19.12.2026 20:00:00')
  expect(csv).toContain('Hinweis;DEMO – KEIN FISKALBELEG')
  expect(csv.replace(/"[^"]*"/g, '')).not.toMatch(/[^\r]\n/)
})

it('CSV-Summen entsprechen den gelieferten Berichtswerten und dem Journal', () => {
  const report = busyReport()
  const csv = dailyReportCsv(report)

  const overview = section(csv, 'Übersicht;')
  expect(overview).toEqual([
    ['Verkäufe', '3', '33,50'],
    ['Stornos', '1', '-20,10'],
    ['Umsatz', '', '13,40'],
    ['Kartenerstattungen bestätigt', '1', '10,00'],
  ])

  const payments = section(csv, 'Zahlungsart;')
  expect(payments).toEqual([
    ['Bar', '14,60', '-10,10', '4,50'],
    ['Karte/Bankomat', '18,90', '-10,00', '8,90'],
    ['Summe', '33,50', '-20,10', '13,40'],
  ])

  const vat = section(csv, 'USt-Satz %;')
  expect(vat.map(row => row[0])).toEqual(['20', '10', '4,9', 'Summe'])
  expect(vat[2]).toEqual(['4,9', '1,33', '0,07', '1,40', '-1,33', '-0,07', '-1,40', '0,00', '0,00', '0,00'])
  const vatSum = vat.at(-1)!
  expect(toCents(vatSum[9]!)).toBe(report.revenueCents)
  expect(toCents(vatSum[7]!) + toCents(vatSum[8]!)).toBe(toCents(vatSum[9]!))
  for (const row of vat.slice(0, -1)) {
    expect(toCents(row[3]!) + toCents(row[6]!)).toBe(toCents(row[9]!))
  }

  const receipts = section(csv, 'Referenz;Zeitpunkt;Art;Bezug')
  expect(receipts.map(row => row[0])).toEqual(['V-41', 'V-42', 'V-43', 'S-44'])
  expect(receipts[3]).toEqual(['S-44', '19.12.2026 12:42:00', 'Storno', 'V-41', '-20,10', '-10,10', '-10,00', '0,00'])
  expect(receipts.reduce((sum, row) => sum + toCents(row[4]!), 0)).toBe(report.revenueCents)
  // Splitzahlung: Bar- und Kartenanteil ergeben den Belegbetrag.
  for (const row of receipts) expect(toCents(row[5]!) + toCents(row[6]!)).toBe(toCents(row[4]!))

  const movements = section(csv, 'Referenz;Zeitpunkt;Schicht;Art')
  expect(movements).toEqual([
    ['B-3', '19.12.2026 14:00:00', 'SCH-2', 'Entnahme', '-50,00', 'Bankeinzahlung; "Filiale" Nord', 'mv-3'],
    ['B-4', '19.12.2026 15:00:00', 'SCH-2', 'Einlage', '20,00', "'=Münzrollen", 'mv-4'],
  ])

  const journal = section(csv, 'Journal-Nr.;')
  expect(journal.map(row => [row[0], row[2], row[3]])).toEqual([
    ['J-10', 'Schicht eröffnet', 'SCH-2'],
    ['J-11', 'Verkauf', 'V-41'],
    ['J-12', 'Verkauf', 'V-42'],
    ['J-13', 'Verkauf', 'V-43'],
    ['J-14', 'Storno', 'S-44'],
    ['J-15', 'Kartenerstattung bestätigt', 'S-44'],
    ['J-16', 'Entnahme', 'B-3'],
    ['J-17', 'Einlage', 'B-4'],
    ['Summe Umsatz', '', ''],
    ['Summe Bargeldbewegung', '', ''],
  ])
  const revenueRow = journal.at(-2)!
  expect(toCents(revenueRow[5]!)).toBe(report.revenueCents)
  // Bar im Journal (Verkäufe/Stornos) = Bar-Saldo der Zahlungsarten.
  expect(toCents(revenueRow[6]!)).toBe(toCents(payments[0]![3]!))
  // Gesamte Bargeldbewegung = Bar-Saldo + Einlagen − Entnahmen.
  expect(toCents(journal.at(-1)![6]!)).toBe(450 + 2000 - 5000)
})

it('exportiert einen leeren Tag mit Nullsummen', () => {
  const csv = dailyReportCsv(emptyReport('2026-12-18'))
  expect(csv.startsWith('\uFEFFTagesbericht;2026-12-18')).toBe(true)
  expect(section(csv, 'Übersicht;')).toEqual([['Verkäufe', '0', '0,00'], ['Stornos', '0', '0,00'], ['Umsatz', '', '0,00'], ['Kartenerstattungen bestätigt', '0', '0,00']])
  expect(section(csv, 'USt-Satz %;')).toEqual([['Summe', '0,00', '0,00', '0,00', '0,00', '0,00', '0,00', '0,00', '0,00', '0,00']])
  expect(section(csv, 'Journal-Nr.;').map(row => row[0])).toEqual(['Summe Umsatz', 'Summe Bargeldbewegung'])
})

it('gleicht Bericht und Journal ab und meldet Abweichungen', () => {
  expect(reportChecks(busyReport()).every(check => check.ok)).toBe(true)
  expect(reportChecks(emptyReport()).every(check => check.ok)).toBe(true)
  const broken = busyReport()
  broken.journal = broken.journal.filter(entry => entry.entryId !== 14)
  const failed = reportChecks(broken).filter(check => !check.ok).map(check => check.label)
  expect(failed).toEqual([
    'Journal (Verkäufe und Stornos) = Umsatz', 'Anzahl Belege im Journal',
    'Stornos · Anzahl', 'Stornos · Journal', 'Stornos · Bar laut Journal',
    'Stornos · Karte/Bankomat laut Journal', 'S-44 · Journalzeile fehlt', 'SCH-2 · Bargeld laut Journal', 'SCH-2 · Barstorno', 'Bargeldänderung laut Journal',
  ])
})

it('zeigt Verkäufe, getrennte Stornos, Zahlungsarten, USt und Journal im Tagesbericht', async () => {
  const storage = reportStorage(() => busyReport())
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()

  expect(storage.dailyReport).toHaveBeenCalledWith('2026-12-19')
  expect(wrapper.get('.report-title').text()).toBe('Tagesbericht 19.12.2026')
  expect(normalize(wrapper.get('.kpi-sales').text())).toBe('Verkäufe (3)€ 33,50')
  expect(normalize(wrapper.get('.kpi-reversals').text())).toBe('Stornos (1)-€ 20,10')
  expect(normalize(wrapper.get('.kpi-net').text())).toBe('Umsatz€ 13,40')
  expect(wrapper.get('.check--ok').text()).toContain('Summen stimmen mit dem Buchungsjournal überein')

  const cells = (selector: string) => wrapper.get(selector).findAll('th, td').map(cell => normalize(cell.text()))
  expect(cells('[data-method="cash"]')).toEqual(['Bar', '€ 14,60', '-€ 10,10', '€ 4,50'])
  expect(cells('[data-method="card"]')).toEqual(['Karte/Bankomat', '€ 18,90', '-€ 10,00', '€ 8,90'])
  expect(cells('.vat-table [data-rate="4.9"]')).toEqual(['4,9 %', '€ 0,00', '€ 0,00', '€ 0,00'])
  expect(cells('.vat-table [data-rate="10"]')).toEqual(['10 %', '€ 4,09', '€ 0,41', '€ 4,50'])
  expect(wrapper.findAll('.vat-table .sub-row')).toHaveLength(3)

  const reversalRow = normalize(wrapper.get('.receipts-table .row-reversal').text())
  expect(reversalRow).toContain('S-44')
  expect(reversalRow).toContain('Storno zu V-41')
  expect(reversalRow).toContain('-€ 20,10')

  const movements = normalize(wrapper.get('.movements-table').text())
  expect(movements).toContain('B-3')
  expect(movements).toContain('-€ 50,00')
  expect(movements).toContain('+€ 20,00')
  expect(wrapper.findAll('.journal-table tbody tr')).toHaveLength(8)
  expect(cells('.journal-table [data-kind="card_refund"]')).toEqual(['J-15', '19.12.2026, 13:00:00', 'Kartenerstattung bestätigt', 'S-44', 'SCH-2', '-€ 10,00', '€ 0,00'])
})

it('lädt andere Tage, verhindert Zukunftsdaten und zeigt leere Tage', async () => {
  const storage = reportStorage(date => date === '2026-12-19' ? busyReport() : emptyReport(date))
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()

  expect(wrapper.get('.next-day').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.report-date').attributes('max')).toBe('2026-12-19')
  await wrapper.get('.prev-day').trigger('click')
  await flushPromises()
  expect(storage.dailyReport).toHaveBeenLastCalledWith('2026-12-18')
  expect(wrapper.text()).toContain('An diesem Tag gibt es keine Buchungen.')
  expect(normalize(wrapper.get('.kpi-net').text())).toBe('Umsatz€ 0,00')

  await wrapper.get('.report-date').setValue('2026-12-01')
  await flushPromises()
  expect(storage.dailyReport).toHaveBeenLastCalledWith('2026-12-01')
  await wrapper.get('.today-button').trigger('click')
  await flushPromises()
  expect(storage.dailyReport).toHaveBeenLastCalledWith('2026-12-19')
  expect(wrapper.text()).not.toContain('keine Buchungen')
})

it('exportiert genau die angezeigten Berichtsdaten über den Adapter', async () => {
  const storage = reportStorage(() => busyReport())
  let finish!: (value: string) => void
  storage.exportCsv.mockImplementationOnce((filename: string) => new Promise<string>((resolve) => {
    finish = () => resolve(`/Berichte/${filename}`)
  }))
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  await wrapper.get('.export-csv').trigger('click')
  expect(wrapper.get('.export-csv').attributes('disabled')).toBeDefined()
  await wrapper.get('.export-csv').trigger('click')
  finish('')
  await flushPromises()

  expect(storage.exportCsv).toHaveBeenCalledTimes(1)
  const [filename, content] = storage.exportCsv.mock.calls[0]!
  expect(filename).toBe('tagesbericht-2026-12-19.csv')
  expect(content).toBe(dailyReportCsv(busyReport()))
  expect(wrapper.get('.ops-notice').text()).toBe('CSV gespeichert: /Berichte/tagesbericht-2026-12-19.csv')
  expect(wrapper.emitted('changed')).toBeUndefined()

  storage.exportCsv.mockResolvedValueOnce(null)
  await wrapper.get('.export-csv').trigger('click')
  await flushPromises()
  expect(wrapper.get('.ops-notice').text()).toBe('Export abgebrochen.')

  storage.exportCsv.mockRejectedValueOnce(new Error('Kein Schreibzugriff'))
  await wrapper.get('.export-csv').trigger('click')
  await flushPromises()
  expect(wrapper.get('.report-error').text()).toBe('Kein Schreibzugriff')
  expect(wrapper.find('.journal-table').exists()).toBe(true)
})

it('meldet Ladefehler und Abweichungen sichtbar', async () => {
  const broken = busyReport()
  broken.payments[0]!.totalCents = 460
  const storage = reportStorage(() => broken)
  storage.dailyReport.mockRejectedValueOnce(new Error('Bericht fehlgeschlagen'))
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  expect(wrapper.get('.report-error').text()).toBe('Bericht fehlgeschlagen')
  expect(wrapper.get('.export-csv').attributes('disabled')).toBeDefined()

  await wrapper.get('.reload-report').trigger('click')
  await flushPromises()
  const warning = normalize(wrapper.get('.check--fail').text())
  expect(warning).toContain('Zahlungsarten = Umsatz: erwartet € 13,40, gefunden € 13,50')
})

it('sperrt den Export bei gegensätzlichen Abweichungen zwischen Bar und Karte', async () => {
  const report = busyReport()
  const [cash, card] = report.payments
  cash!.salesCents++
  cash!.totalCents++
  card!.salesCents--
  card!.totalCents--
  expect(cash!.totalCents + card!.totalCents).toBe(report.revenueCents)
  const storage = reportStorage(() => report)
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  expect(wrapper.get('.check--fail').text()).toContain('Verkäufe · Bar laut Journal')
  expect(wrapper.get('.check--fail').text()).toContain('Verkäufe · Karte/Bankomat laut Journal')
  expect(wrapper.get('.export-csv').attributes('disabled')).toBeDefined()
  await wrapper.get('.export-csv').trigger('click')
  expect(storage.exportCsv).not.toHaveBeenCalled()
})

it('erkennt falsche USt und ausgeglichene Fehler bei Einlagen und Entnahmen', () => {
  const report = busyReport()
  report.vat[0]!.total.vatCents++
  report.vat[0]!.total.netCents--
  report.movements[0]!.amountCents++
  report.movements[1]!.amountCents++
  expect(reportChecks(report).filter(check => !check.ok).map(check => check.label)).toEqual([
    '20 % · USt', 'Einlage laut Liste', 'Entnahme laut Liste',
    'J-16 · Kassenbewegung und Journal stimmen nicht überein', 'J-17 · Kassenbewegung und Journal stimmen nicht überein',
  ])
})

it('gleicht die Bargeldänderung und den Schichtabschluss mit der CSV ab', async () => {
  const report = busyReport()
  report.shifts = [{
    openCardRefundCents: 0, openCardRefundCount: 0,
    shiftId: 2, status: 'closed', openRequestId: 'begin', closeRequestId: 'end',
    openedAt: '2026-12-19T06:00:00.000Z', closedAt: '2026-12-19T18:00:00.000Z',
    openingCents: 15000, expectedCents: 12450, countedCents: 12400, differenceCents: -50,
    totals: {
      tipCents: 0, openingCents: 15000, depositCents: 2000, withdrawalCents: 5000,
      cashSalesCents: 1460, cashRefundCents: 1010, expectedCents: 12450,
    },
    movements: report.movements,
  }]
  report.journal.push({
    tipCents: 0, entryId: 18, createdAt: '2026-12-19T18:00:00.000Z', kind: 'shift_close', shiftId: 2,
    saleId: null, movementId: null, amountCents: 12400, cashCents: 0,
  })
  const storage = reportStorage(() => report)
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  expect(normalize(wrapper.get('.cash-summary').text())).toContain('Veränderung-€ 25,50')
  expect(normalize(wrapper.get('.diff-cell').text())).toBe('-€ 0,50')
  await wrapper.get('.export-csv').trigger('click')
  await flushPromises()
  const csv = storage.exportCsv.mock.calls[0]![1]
  expect(section(csv, 'Bargeld;Betrag')).toEqual([
    ['Barumsatz nach Stornos', '4,50'], ['Einlagen', '20,00'],
    ['Entnahmen', '-50,00'], ['Bargeldänderung', '-25,50'],
  ])
  expect(csv).toContain(';150,00;124,50;124,00;-0,50')
})

it('hält den letzten Bericht beim Datumswechsel nicht zum Export bereit', async () => {
  const storage = reportStorage(() => busyReport())
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  await wrapper.get('.prev-day').trigger('click')
  await flushPromises()
  expect(wrapper.get('.report-error').text()).toContain('Berichtsdatum')
  expect(wrapper.find('.report-title').exists()).toBe(false)
  expect(wrapper.get('.export-csv').attributes('disabled')).toBeDefined()
})

it('erlaubt nach Mitternacht in Wien den neuen Tag ohne Neustart', async () => {
  vi.useRealTimers()
  vi.useFakeTimers({ toFake: ['Date', 'setInterval', 'clearInterval'] })
  vi.setSystemTime(new Date('2026-12-19T22:59:59.500Z'))
  const storage = reportStorage(emptyReport)
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  expect(wrapper.get('.today-button').attributes('disabled')).toBeDefined()
  await vi.advanceTimersByTimeAsync(1000)
  await wrapper.get('.today-button').trigger('click')
  await flushPromises()
  expect(storage.dailyReport).toHaveBeenLastCalledWith('2026-12-20')
  expect(wrapper.get('.report-title').text()).toContain('20.12.2026')
  wrapper.unmount()
})

it('sperrt den Export für abweichende Schicht- und Erstattungswerte', async () => {
  const cases: Array<(r: DailyReport) => void> = [
    r => { r.shifts[0]!.totals.cashSalesCents++ },
    r => { r.shifts[0]!.expectedCents = 12500 },
    r => { r.shifts[0]!.differenceCents = 5 },
    r => { r.shifts[0]!.openedAt = '2026-12-19T06:00:01.000Z' },
    r => { r.shifts.length = 0 },
    r => { r.openCardRefundCents = 1000 },
    r => { r.cardRefundsConfirmedCents++ },
    r => { r.confirmedCardRefunds[0]!.amountCents++ },
    r => { r.confirmedCardRefunds[0]!.confirmedAt = '2026-12-19T12:01:00.000Z' },
    r => { r.receipts[3]!.cardRefundConfirmedAt = null },
    r => { r.journal.find(e => e.kind === 'card_refund')!.amountCents++ },
    r => { r.journal.find(e => e.kind === 'card_refund')!.createdAt = '2026-12-19T12:01:00.000Z' },
  ]
  const storage = reportStorage(busyReport)
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  for (const change of cases) {
    const report = busyReport()
    change(report)
    storage.dailyReport.mockResolvedValueOnce(report)
    await wrapper.get('.reload-report').trigger('click')
    await flushPromises()
    expect(wrapper.get('.export-csv').attributes('disabled'), String(change)).toBeDefined()
    await wrapper.get('.export-csv').trigger('click')
  }
  expect(storage.exportCsv).not.toHaveBeenCalled()
})

it('zeigt eine später bestätigte Erstattung am Bestätigungstag ohne erneuten Umsatz', async () => {
  const report = emptyReport()
  const old = busyReport()
  report.journal = old.journal.filter(e => e.kind === 'card_refund')
  report.confirmedCardRefunds = old.confirmedCardRefunds
  report.cardRefundsConfirmedCents = 1000
  const storage = reportStorage(() => report)
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  expect(normalize(wrapper.get('.confirmed-refunds').text())).toContain('€ 10,00')
  expect(normalize(wrapper.get('.kpi-net').text())).toContain('€ 0,00')
  await wrapper.get('.export-csv').trigger('click')
  await flushPromises()
  expect(storage.exportCsv.mock.calls[0]![1]).toContain('Kartenerstattungen bestätigt;1;10,00')
  expect(storage.exportCsv.mock.calls[0]![1]).toContain('S-44;19.12.2026 13:00:00;10,00')
})

it('prüft Schichtabschlüsse und lässt schichtübergreifende Tage zu', () => {
  const report = busyReport()
  const shift = report.shifts[0]!
  shift.status = 'closed'
  shift.closedAt = '2026-12-20T05:30:00.000Z'
  shift.countedCents = 12400
  shift.differenceCents = -50
  shift.closeRequestId = 'end'
  expect(reportChecks(report).every(check => check.ok)).toBe(true)
  shift.differenceCents = -51
  expect(reportChecks(report).some(check => !check.ok)).toBe(true)
  shift.differenceCents = -50
  shift.closedAt = '2026-12-19T18:00:00.000Z'
  expect(reportChecks(report).some(check => !check.ok)).toBe(true)
  report.journal.push({
    entryId: 18, kind: 'shift_close', createdAt: shift.closedAt, amountCents: 12400,
    shiftId: 2, cashCents: 0, tipCents: 0, movementId: null, saleId: null,
  })
  expect(reportChecks(report).every(check => check.ok)).toBe(true)
  report.journal.at(-1)!.amountCents++
  expect(reportChecks(report).some(check => !check.ok)).toBe(true)
})

it('weist Trinkgeld separat von Umsatz und Barverkäufen aus', () => {
  const report = busyReport()
  report.receipts[0]!.tipCents = 50
  report.journal[1]!.tipCents = 50
  report.journal[1]!.cashCents += 50
  report.tipCents = 50
  report.cashFlowCents += 50
  report.shifts[0]!.totals.tipCents = 50
  report.shifts[0]!.expectedCents = report.shifts[0]!.totals.expectedCents += 50
  expect(reportChecks(report).every(check => check.ok)).toBe(true)
  const csv = dailyReportCsv(report)
  expect(csv).toContain('Bartrinkgeld;;0,50')
  expect(csv).toContain('Summe Umsatz;;;;;13,40;4,50')
  expect(csv).toContain('Bargeldänderung;-25,00')
})

it('sperrt den Export auch bei vertauschten Referenzen und ausgeglichenen Einzelfehlern', async () => {
  const cases: Array<(r: DailyReport) => void> = [
    r => { r.journal[1]!.saleId = 42; r.journal[2]!.saleId = 41 },
    r => { r.receipts[0]!.cashCents++; r.receipts[0]!.cardCents--; r.receipts[1]!.cashCents--; r.receipts[1]!.cardCents++ },
    r => { r.movements[0]!.movementId = 4; r.movements[1]!.movementId = 3 },
    r => { r.journal[6]!.amountCents++ },
    r => { r.journal[6]!.entryId = r.journal[7]!.entryId },
    r => { r.receipts[1]!.shiftId = 3 },
    r => { r.receipts[2]!.createdAt = '2026-12-19T13:00:00.000Z' },
  ]
  const storage = reportStorage(busyReport)
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report', getReceipt: vi.fn() } })
  await flushPromises()
  for (const change of cases) {
    const report = busyReport()
    change(report)
    storage.dailyReport.mockResolvedValueOnce(report)
    await wrapper.get('.reload-report').trigger('click')
    await flushPromises()
    expect(wrapper.get('.check--fail').text()).toContain('CSV-Export gesperrt')
    expect(wrapper.get('.report-copy').attributes('disabled')).toBeDefined()
    await wrapper.get('.export-csv').trigger('click')
  }
  expect(storage.exportCsv).not.toHaveBeenCalled()
})

it('öffnet die gespeicherte Stornokopie mit ursprünglichem Kopf und kehrt zum Bericht zurück', async () => {
  const storage = reportStorage(busyReport)
  const reversal = {
    ...busyReport().receipts[3]!,
    business: { name: 'Teststand West', address: 'Testplatz 1', registerId: 'DEMO-01' },
    lines: [{ lineId: 'a', productId: 'a', name: 'Grillplatte', unitPriceCents: 2010, quantity: 1, vatRate: 10 as const, extras: [], note: '' }],
    payments: [
      { method: 'cash' as const, tenderedCents: -1010, amountCents: -1010, confirmed: true },
      { method: 'card' as const, tenderedCents: -1000, amountCents: -1000, confirmed: true },
    ],
    isReversed: false, reversedBySaleId: null, reversalReason: 'Falsche Bestellung',
  }
  const getReceipt = vi.fn(async () => reversal)
  const wrapper = mount(OperationsDialog, { attachTo: document.body, props: { storage, initialTab: 'report', getReceipt } })
  await flushPromises()
  const button = wrapper.get<HTMLButtonElement>('.row-reversal .report-copy')
  button.element.focus()
  await button.trigger('click')
  await flushPromises()
  expect(getReceipt).toHaveBeenCalledExactlyOnceWith(44)
  const paper = document.querySelector('.receipt-paper[data-mode="copy"]')!
  expect(paper.querySelector('.receipt-demo')?.textContent).toContain('KEIN FISKALBELEG')
  expect(paper.querySelector('.receipt-business')?.textContent).toBe('Teststand West')
  expect(paper.querySelector('.receipt-copy')?.textContent).toBe('KOPIE')
  expect(paper.querySelector('.receipt-number')?.textContent).toBe('44')
  expect(paper.querySelector('.receipt-original-ref')?.textContent).toBe('41')
  expect(wrapper.get('.ops-backdrop').attributes('aria-hidden')).toBe('true')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(document.querySelector('.receipt-dialog')).toBeNull()
  expect(document.activeElement).toBe(button.element)
  expect(wrapper.emitted('close')).toBeUndefined()
  expect(wrapper.emitted('changed')).toBeUndefined()
  expect(storage.dailyReport).toHaveBeenCalledTimes(1)
  expect(storage.cashMovement).not.toHaveBeenCalled()

  getReceipt.mockResolvedValueOnce({ ...reversal, saleId: 45 })
  await button.trigger('click')
  await flushPromises()
  expect(wrapper.get('.ops-error').text()).toContain('Beleg weicht vom Tagesbericht ab')
  expect(document.querySelector('.receipt-dialog')).toBeNull()
})

it('weist gemischte und manuelle Kartenumsätze nach Anbieter aus', () => {
  const report = busyReport()
  for (const receipt of report.receipts) {
    if (receipt.saleId === 41 || receipt.reversalOfSaleId === 41) {
      receipt.terminal = { provider: 'stripe', reference: 'pi_test', message: '', status: 'refunded' }
    }
  }
  const csv = dailyReportCsv(report)
  expect(csv).toContain('Stripe Terminal;10,00;-10,00;0,00')
  expect(csv).toContain('Manuell;8,90;0,00;8,90')
})

it('lädt eine vollständige Wiener Woche als geprüfte Zusammenfassung', async () => {
  const storage = reportStorage(emptyReport)
  storage.periodReport = vi.fn(async ({ from, to }) => ({
    ...emptyReport(from), endDate: to, detail: false, journalGross: 0, checkedReceipts: 0, groups: [], articles: [],
  }))
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  await wrapper.findAll('.report-tools button').find(button => button.text() === 'Woche')!.trigger('click')
  await flushPromises()
  expect(storage.periodReport).toHaveBeenCalledWith({ from: '2026-12-14', to: '2026-12-20', detail: false })
  expect(wrapper.text()).toContain('Zusammenfassung ohne Einzelbuchungen')
  await wrapper.get('.export-csv').trigger('click')
  await flushPromises()
  expect(storage.exportCsv).toHaveBeenCalledWith('kassenbericht-2026-12-14_2026-12-20.csv', expect.stringContaining('Warengruppen'))
})

it('erkennt falsche Gruppensummen auch ohne Einzelzeilen', () => {
  const report: DailyReport = { ...emptyReport(), detail: false, checkedReceipts: 0, journalGross: 0,
    groups: [{ id: 's', name: 'Speisen', quantity: 1, grossCents: 2 }] }
  expect(reportChecks(report).some(c => !c.ok && c.label.startsWith('Warengruppen'))).toBe(true)
})

it('weist Fremdwährung im Bericht und CSV getrennt aus', () => {
  const report: DailyReport = { ...emptyReport(), foreign: { USD: { units: 4001, euroCents: 3650 } } }
  expect(dailyReportCsv(report)).toContain('USD;40,01;36,50')
})

it('trennt geänderte Zeiträume vom geladenen Bericht und sperrt die Ausgabe bis zum Laden', async () => {
  const storage = reportStorage(emptyReport)
  storage.periodReport = vi.fn(async ({ from, to }) => ({
    ...emptyReport(from), endDate: to, detail: false, journalGross: 0, checkedReceipts: 0, groups: [], articles: [],
  }))
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  await wrapper.findAll('.report-tools button').find(button => button.text() === 'Zeitraum')!.trigger('click')
  const [from, to] = wrapper.findAll('.report-range input')
  const load = wrapper.get('.report-range button')
  const output = () => wrapper.findAll('.export-csv:enabled, .report-print button:enabled')
  await to!.setValue('2026-12-18')
  expect(wrapper.get('#report-end-error').text()).toContain('Enddatum')
  expect(load.attributes('disabled')).toBeDefined()
  expect(output()).toHaveLength(0)
  expect(storage.periodReport).not.toHaveBeenCalled()
  await from!.setValue('2026-12-17')
  expect(load.attributes('disabled')).toBeUndefined()
  expect(output()).toHaveLength(0)
  await load.trigger('click')
  await flushPromises()
  expect(wrapper.get('.loaded-range').text()).toContain('17.12.2026 – 18.12.2026')
  expect(output()).toHaveLength(3)
  await from!.setValue('')
  expect(output()).toHaveLength(0)
  expect(wrapper.get('.loaded-range').text()).toContain('17.12.2026 – 18.12.2026')
})

it.each(['2027-01-01', ''])('lädt den Monat trotz ungültigem Start „%s“ und sperrt die alte Ausgabe', async start => {
  const storage = reportStorage(emptyReport)
  let finish!: (value: DailyReport) => void
  storage.periodReport = vi.fn(() => new Promise<DailyReport>(resolve => { finish = resolve }))
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab: 'report' } })
  await flushPromises()
  const preset = (name: string) => wrapper.findAll('.report-tools button').find(button => button.text() === name)!
  const output = () => wrapper.findAll('.export-csv:enabled, .report-print button:enabled')
  await preset('Zeitraum').trigger('click')
  await wrapper.get('.report-range input').setValue(start)
  expect(output()).toHaveLength(0)
  await preset('Monat').trigger('click')
  expect(storage.periodReport).toHaveBeenCalledWith({ from: '2026-12-01', to: '2026-12-31', detail: false })
  expect(output()).toHaveLength(0)
  finish({ ...emptyReport('2026-12-01'), endDate: '2026-12-31', detail: false, journalGross: 0, checkedReceipts: 0, groups: [], articles: [] })
  await flushPromises()
  expect(preset('Monat').attributes('aria-pressed')).toBe('true')
  expect(normalize(wrapper.get('.report-title').text())).toContain('01.12.2026 – 31.12.2026')
  expect(output()).toHaveLength(3)
})
