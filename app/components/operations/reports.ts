import { centsToEuroInput } from '../register/euro'
import { formatEuro } from '../../domain/register'
import { PrintDocument } from '../receipts/receipt'
import { formatIsoDate, formatViennaDateTime, formatVatRate, shiftDate } from './operations'
import type { DailyReport, Shift } from './types'

export const presets = ['Tag', 'Woche', 'Monat', 'Jahr', 'Zeitraum'] as const
export type Preset = typeof presets[number]

export function interval(date: string, preset: Preset, end = date) {
  const d = new Date(date + 'T12:00:00Z')
  const year = date.slice(0, 4)
  if (preset === 'Woche') {
    const from = shiftDate(date, -(d.getUTCDay() + 6) % 7)
    return { from, to: shiftDate(from, 6) }
  }
  if (preset === 'Monat') {
    const to = new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).toISOString().slice(0, 10)
    return { from: date.slice(0, 8) + '01', to }
  }
  if (preset === 'Jahr') return { from: year + '-01-01', to: year + '-12-31' }
  return { from: date, to: preset === 'Tag' ? date : end }
}

export function reportRows(report: DailyReport, part: 'report' | 'groups' | Shift = 'report') {
  const doc = new PrintDocument()
  doc.text('KASSENBERICHT – KEIN BELEG', { bold: true, center: true })
  doc.text(formatIsoDate(report.date) + ' – ' + formatIsoDate(report.endDate ?? report.date))
  if (report.employeeName) doc.text('Auswertung für ' + report.employeeName)
  if (!report.fiscal) doc.text('DEMO')
  if (part === 'report') {
    doc.pair('Verkäufe (' + report.sales.count + ')', formatEuro(report.sales.amountCents))
    doc.pair('Stornos (' + report.reversals.count + ')', formatEuro(report.reversals.amountCents))
    doc.pair('Umsatz', formatEuro(report.revenueCents))
    for (const payment of report.payments) doc.pair(payment.method === 'cash' ? 'Bar' : 'Karte', formatEuro(payment.totalCents))
    for (const v of report.vat) {
      doc.pair('Brutto ' + formatVatRate(v.vatRate), formatEuro(v.total.grossCents))
      doc.pair('USt ' + formatVatRate(v.vatRate), formatEuro(v.total.vatCents))
    }
    for (const [code, h] of Object.entries(report.foreign ?? {})) doc.pair(centsToEuroInput(h.units) + ' ' + code, formatEuro(h.euroCents))
    doc.pair('Einlagen', formatEuro(report.depositsCents))
    doc.pair('Entnahmen', formatEuro(report.withdrawalsCents))
    doc.pair('Trinkgeld', formatEuro(report.tipCents))
    doc.pair('Bargeldbewegung', formatEuro(report.cashFlowCents))
    for (const p of report.operators ?? []) {
      doc.pair(p.name + ' · ' + p.sales + ' Verkäufe', formatEuro(p.revenue))
      doc.pair(p.reversals + ' Stornos', formatEuro(p.reversalCents))
    }
  } else if (part === 'groups') {
    for (const [heading, rows] of [['Warengruppen', report.groups], ['Artikel', report.articles], ['Aktionen', report.bundles], ['Freie Artikel', report.openPrices]] as const) {
      doc.text(heading, { bold: true })
      for (const row of rows ?? []) doc.pair(row.quantity + ' × ' + row.name, formatEuro(row.grossCents))
    }
    doc.pair('Umsatz', formatEuro(report.revenueCents))
  } else {
    doc.text('Schichtabschluss SCH-' + part.shiftId, { bold: true })
    doc.text(formatViennaDateTime(part.openedAt) + ' ' + (part.openedByName ?? ''))
    if (part.closedAt) doc.text(formatViennaDateTime(part.closedAt) + ' ' + (part.closedByName ?? ''))
    doc.pair('Anfangsbestand', formatEuro(part.openingCents))
    doc.pair('Soll', formatEuro(part.totals.expectedCents))
    doc.pair('Ist', formatEuro(part.countedCents ?? 0))
    for (const [code, h] of Object.entries(part.foreign ?? {})) doc.pair(code + ' Soll / Ist', centsToEuroInput(h.units) + ' / ' + centsToEuroInput(h.countedUnits ?? 0))
    doc.pair('Differenz', formatEuro(part.differenceCents ?? 0))
    for (const [phase, counts] of [['Eröffnung', part.openingCounts], ['Abschluss', part.closingCounts]] as const) {
      if (!counts || !Object.keys(counts).length) continue
      doc.text('Münzliste ' + phase, { bold: true })
      for (const [value, n] of Object.entries(counts).reverse()) doc.pair(n + ' × ' + formatEuro(Number(value)), formatEuro(n * Number(value)))
    }
  }
  const drawer = part === 'report' ? report.drawer : part === 'groups' ? undefined : part.drawer
  if (drawer) doc.text('Lade ' + drawer.total + ' · mit Beleg ' + drawer.withSale + ' · ohne Beleg ' + drawer.manual)
  return doc.rows
}
