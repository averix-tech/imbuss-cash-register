import { providerLabels, type Provider } from '../payments/types'
import { formatEuro } from '../../domain/register'
import { formatReceiptTime, formatVatRate } from '../receipts/receipt'
import type {
  CashMovement,
  CashMovementKind,
  DailyReport,
  JournalEntry,
  JournalKind,
  ShiftTotals,
} from './types'

export const MOVEMENT_LABELS: Record<CashMovementKind, string> = {
  deposit: 'Einlage',
  withdrawal: 'Entnahme',
}

export const JOURNAL_LABELS: Record<JournalKind, string> = {
  sale: 'Verkauf',
  reversal: 'Storno',
  card_refund: 'Kartenerstattung bestätigt',
  shift_open: 'Schicht eröffnet',
  deposit: 'Einlage',
  withdrawal: 'Entnahme',
  shift_close: 'Schicht abgeschlossen',
}

export const PAYMENT_LABELS = { cash: 'Bar', card: 'Karte/Bankomat' } as const

const viennaDateParts = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Europe/Vienna',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
})

/** Kalendertag in Europe/Vienna als YYYY-MM-DD. */
export function viennaDate(at: Date = new Date()): string {
  const parts = Object.fromEntries(viennaDateParts.formatToParts(at).map(part => [part.type, part.value]))
  return `${parts.year}-${parts.month}-${parts.day}`
}

/** Prüft ein echtes Kalenderdatum im Format YYYY-MM-DD. */
export function isIsoDate(value: string): boolean {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value)
  if (!match) return false
  const [year, month, day] = [Number(match[1]), Number(match[2]), Number(match[3])]
  const date = new Date(Date.UTC(year, month - 1, day))
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day
}

/** Verschiebt ein YYYY-MM-DD-Datum um ganze Tage (kalendarisch, ohne Zeitzone). */
export function shiftDate(value: string, days: number): string {
  const [year, month, day] = value.split('-').map(Number)
  const date = new Date(Date.UTC(year!, month! - 1, day! + days))
  return date.toISOString().slice(0, 10)
}

/** „2026-12-19“ → „19.12.2026“. */
export function formatIsoDate(value: string): string {
  return isIsoDate(value) ? value.split('-').reverse().join('.') : value
}

/** Zeitpunkt in Wiener Ortszeit, z. B. „19.12.2026, 12:30:05“. */
export function formatViennaDateTime(value: string): string {
  return formatReceiptTime(value)
}

/** Euro mit ausdrücklichem Vorzeichen für Differenzen, z. B. „+€ 3,00“ oder „-€ 5,00“. */
export function formatSignedEuro(cents: number): string {
  return cents > 0 ? `+${formatEuro(cents)}` : formatEuro(cents)
}

export type DifferenceKind = 'shortage' | 'surplus' | 'balanced'

export function differenceKind(differenceCents: number): DifferenceKind {
  if (differenceCents < 0) return 'shortage'
  if (differenceCents > 0) return 'surplus'
  return 'balanced'
}

export const DIFFERENCE_LABELS: Record<DifferenceKind, string> = {
  shortage: 'Fehlbetrag',
  surplus: 'Überschuss',
  balanced: 'Kasse stimmt',
}

/** Sollbestand aus den Teilsalden; dient nur zur Plausibilitätsprüfung der gelieferten Daten. */
export function expectedFromTotals(totals: ShiftTotals): number {
  return totals.openingCents + totals.depositCents - totals.withdrawalCents
    + totals.cashSalesCents - totals.cashRefundCents + totals.tipCents - (totals.foreignCents ?? 0)
}

/** Vorzeichenbehafteter Kassenbetrag einer Bewegung (Entnahme negativ). */
export function movementSignedCents(movement: Pick<CashMovement, 'kind' | 'amountCents'>): number {
  return movement.kind === 'withdrawal' ? -movement.amountCents : movement.amountCents
}

/** Lesbare Belegreferenzen für Anzeige und CSV. */
export const ref = {
  sale: (saleId: number) => `V-${saleId}`,
  reversal: (saleId: number) => `S-${saleId}`,
  movement: (movementId: number) => `B-${movementId}`,
  shift: (shiftId: number) => `SCH-${shiftId}`,
  journal: (entryId: number) => `J-${entryId}`,
}

/** Referenz des Vorgangs, auf den sich eine Journalzeile bezieht. */
export function journalReference(entry: JournalEntry): string {
  switch (entry.kind) {
    case 'sale':
      return entry.saleId === null ? '' : ref.sale(entry.saleId)
    case 'reversal':
    case 'card_refund':
      return entry.saleId === null ? '' : ref.reversal(entry.saleId)
    case 'deposit':
    case 'withdrawal':
      return entry.movementId === null ? '' : ref.movement(entry.movementId)
    case 'shift_open':
    case 'shift_close':
      return entry.shiftId === null ? '' : ref.shift(entry.shiftId)
  }
}

export type ReportCheck = { ok: boolean, label: string, expectedCents: number, actualCents: number, count?: boolean, mismatch?: boolean }

/**
 * Gleicht die gelieferten Summen untereinander und mit dem Journal ab. Die
 * Anzeige verwendet weiterhin unverändert die gelieferten Werte.
 */
export function reportChecks(report: DailyReport): ReportCheck[] {
  const sum = (values: number[]) => values.reduce((total, value) => total + value, 0)
  const revenueJournal = report.journal.filter(entry => entry.kind === 'sale' || entry.kind === 'reversal')
  const checks: ReportCheck[] = []
  function compare(label: string, expectedCents: number, actualCents: number, count = false) {
    const ok = Number.isSafeInteger(expectedCents) && expectedCents === actualCents
    checks.push({ label, expectedCents, actualCents, ok, count })
  }
  compare('Verkäufe + Stornos = Umsatz', report.revenueCents, report.sales.amountCents + report.reversals.amountCents)
  compare('Zahlungsarten = Umsatz', report.revenueCents, sum(report.payments.map(p => p.totalCents)))
  compare('USt-Gruppen brutto = Umsatz', report.revenueCents, sum(report.vat.map(v => v.total.grossCents)))
  if (report.groups) compare('Warengruppen = Umsatz', report.revenueCents, sum(report.groups.map(g => g.grossCents)))
  if (report.articles) compare('Artikel = Umsatz', report.revenueCents, sum(report.articles.map(g => g.grossCents)))
  if (report.detail === false) {
    compare('Geprüfte Belege', report.sales.count + report.reversals.count, report.checkedReceipts ?? -1, true)
    compare('Journal = Umsatz', report.revenueCents, report.journalGross ?? NaN)
    compare('Bargeld laut Journal', report.cashFlowCents, report.depositsCents - report.withdrawalsCents
      + report.tipCents + (report.payments.find(p => p.method === 'cash')?.totalCents ?? 0))
    return checks
  }
  compare('Belege = Umsatz', report.revenueCents, sum(report.receipts.map(r => r.totalCents)))
  compare('Journal (Verkäufe und Stornos) = Umsatz', report.revenueCents, sum(revenueJournal.map(e => e.amountCents)))
  compare('Anzahl Belege im Journal', report.sales.count + report.reversals.count, revenueJournal.length, true)

  // Eine Differenz bei Bar darf weder durch Karte noch durch ein Storno verdeckt werden.
  for (const kind of ['sale', 'reversal'] as const) {
    const reversal = kind === 'reversal'
    const label = reversal ? 'Stornos' : 'Verkäufe'
    const totals = reversal ? report.reversals : report.sales
    const entries = revenueJournal.filter(e => e.kind === kind)
    const receipts = report.receipts.filter(r => r.isReversal === reversal)
    compare(label + ' · Anzahl', totals.count, entries.length, true)
    compare(label + ' · Journal', totals.amountCents, sum(entries.map(e => e.amountCents)))
    compare(label + ' · USt-Gruppen', totals.amountCents,
      sum(report.vat.map(v => (reversal ? v.reversals : v.sales).grossCents)))
    for (const method of ['cash', 'card'] as const) {
      const payment = report.payments.find(p => p.method === method)
      const amount = (reversal ? payment?.reversalCents : payment?.salesCents) ?? 0
      const part = label + ' · ' + PAYMENT_LABELS[method]
      compare(part + ' laut Belegen', amount, sum(receipts.map(r => method === 'cash' ? r.cashCents : r.cardCents)))
      compare(part + ' laut Journal', amount, sum(entries.map(e => method === 'cash' ? e.cashCents - e.tipCents : e.amountCents - e.cashCents + e.tipCents)))
    }
  }
  for (const p of report.payments) {
    compare(PAYMENT_LABELS[p.method] + ' · Saldo', p.salesCents + p.reversalCents, p.totalCents)
  }
  for (const group of report.vat) {
    const label = formatVatRate(group.vatRate)
    for (const [part, title] of [['sales', 'Verkäufe'], ['reversals', 'Stornos'], ['total', 'Saldo']] as const) {
      const v = group[part]
      compare(label + ' · ' + title, v.grossCents, v.netCents + v.vatCents)
    }
    compare(label + ' · Brutto', group.total.grossCents, group.sales.grossCents + group.reversals.grossCents)
    compare(label + ' · USt', group.total.vatCents, group.sales.vatCents + group.reversals.vatCents)
  }
  for (const kind of ['deposit', 'withdrawal'] as const) {
    const expected = kind === 'deposit' ? report.depositsCents : -report.withdrawalsCents
    compare(MOVEMENT_LABELS[kind] + ' laut Journal', expected, sum(report.journal.filter(e => e.kind === kind).map(e => e.cashCents)))
    compare(MOVEMENT_LABELS[kind] + ' laut Liste', expected, sum(report.movements.filter(m => m.kind === kind).map(movementSignedCents)))
  }
  // Bestätigungen können auch zu einem Storno eines früheren Tages gehören.
  const day = (value: string) => {
    if (!Number.isFinite(Date.parse(value))) return false
    const date = viennaDate(new Date(value))
    return date >= report.date && date <= (report.endDate ?? report.date)
  }
  const verify = (label: string, valid: boolean) => {
    if (!valid) checks.push({ label, expectedCents: 1, actualCents: 0, ok: false, mismatch: true })
  }
  // Gleiche Tagessummen reichen nicht aus, wenn zwei Belege oder Bewegungen
  // vertauscht sind. Jede Referenz muss genau einer Journalzeile entsprechen.
  const numbers = new Set<number>()
  const receipts = new Map(report.receipts.map(r => [r.saleId, r]))
  const movements = new Map(report.movements.map(m => [m.movementId, m]))
  verify('Doppelte Belegnummer', receipts.size === report.receipts.length)
  verify('Doppelte Bewegungsnummer', movements.size === report.movements.length)
  for (const entry of report.journal) {
    const id = ref.journal(entry.entryId)
    verify(id + ' · Journalnummer oder Buchungstag ungültig',
      Number.isSafeInteger(entry.entryId) && entry.entryId > 0 && !numbers.has(entry.entryId) && day(entry.createdAt))
    numbers.add(entry.entryId)
    if (entry.kind === 'sale' || entry.kind === 'reversal') {
      const row = entry.saleId === null ? undefined : receipts.get(entry.saleId)
      verify(id + ' · Beleg und Journal stimmen nicht überein', !!row
        && entry.movementId === null && row.isReversal === (entry.kind === 'reversal')
        && (row.isReversal ? !!row.reversalOfSaleId && row.reversalOfSaleId < row.saleId : row.reversalOfSaleId === null)
        && row.createdAt === entry.createdAt && row.shiftId === entry.shiftId
        && row.totalCents === entry.amountCents && row.totalCents === row.cashCents + row.cardCents
        && row.cashCents + row.tipCents === entry.cashCents && row.tipCents === entry.tipCents)
      if (row) receipts.delete(row.saleId)
    } else if (entry.kind === 'deposit' || entry.kind === 'withdrawal') {
      const row = entry.movementId === null ? undefined : movements.get(entry.movementId)
      verify(id + ' · Kassenbewegung und Journal stimmen nicht überein', !!row
        && entry.saleId === null && row.kind === entry.kind && row.amountCents > 0
        && row.createdAt === entry.createdAt && row.shiftId === entry.shiftId
        && movementSignedCents(row) === entry.amountCents && entry.cashCents === entry.amountCents && entry.tipCents === 0)
      if (row) movements.delete(row.movementId)
    }
  }
  for (const row of receipts.values()) {
    verify((row.isReversal ? ref.reversal(row.saleId) : ref.sale(row.saleId)) + ' · Journalzeile fehlt', false)
  }
  for (const id of movements.keys()) verify(ref.movement(id) + ' · Journalzeile fehlt', false)

  const confirmations = new Map(report.confirmedCardRefunds.map(c => [c.saleId, c]))
  const refunds = report.journal.filter(e => e.kind === 'card_refund')
  const refundIds = new Set(refunds.map(e => e.saleId))
  verify('Eindeutige Kartenerstattungen', confirmations.size === report.confirmedCardRefunds.length
    && refunds.length === confirmations.size && refundIds.size === refunds.length)
  for (const e of refunds) {
    const confirmation = e.saleId === null ? undefined : confirmations.get(e.saleId)
    verify(ref.journal(e.entryId) + ' · Kartenerstattung', !!confirmation && confirmation.amountCents > 0
      && -e.amountCents === confirmation.amountCents && e.createdAt === confirmation.confirmedAt
      && day(e.createdAt) && e.cashCents === 0)
  }
  const cardReversals = report.receipts.filter(r => r.isReversal && r.cardCents < 0)
  const outstanding = cardReversals.filter(r => !r.cardRefundConfirmedAt)
  compare('Kartenerstattungen offen', report.openCardRefundCents, sum(outstanding.map(r => -r.cardCents)))
  compare('Kartenerstattungen bestätigt', report.cardRefundsConfirmedCents, sum(refunds.map(e => -e.amountCents)))
  for (const r of report.receipts) {
    const confirmation = confirmations.get(r.saleId)
    const at = r.cardRefundConfirmedAt
    verify('Erstattungsstatus Beleg ' + r.saleId, (!at || (r.isReversal && r.cardCents < 0 && Number.isFinite(Date.parse(at))))
      && (at && day(at) ? !!confirmation && confirmation.confirmedAt === at && confirmation.amountCents === -r.cardCents : !confirmation))
  }

  const events = report.journal.filter(e => e.kind === 'shift_open' || e.kind === 'shift_close')
  const shiftIds = new Set(events.map(e => e.shiftId))
  verify('Schichten im Journal', shiftIds.size === report.shifts.length
    && new Set(report.shifts.map(s => s.shiftId)).size === report.shifts.length)
  for (const shift of report.shifts) {
    const label = ref.shift(shift.shiftId)
    const totals = shift.totals
    const rows = report.journal.filter(e => e.shiftId === shift.shiftId)
    const opens = rows.filter(e => e.kind === 'shift_open')
    const closes = rows.filter(e => e.kind === 'shift_close')
    const started = day(shift.openedAt)
    const ended = !!shift.closedAt && day(shift.closedAt)
    verify(label + ' · Eröffnung', shiftIds.has(shift.shiftId) && (started || ended)
      && opens.length === Number(started) && opens.every(e => e.createdAt === shift.openedAt
        && e.amountCents === shift.openingCents && e.cashCents === 0))
    verify(label + ' · Abschluss', closes.length === Number(ended) && closes.every(e =>
      e.createdAt === shift.closedAt && e.amountCents === shift.countedCents && e.cashCents === 0))
    compare(label + ' · Anfangsbestand', shift.openingCents, totals.openingCents)
    compare(label + ' · Sollbestand', totals.expectedCents, expectedFromTotals(totals))
    if (shift.expectedCents !== null) compare(label + ' · gespeichertes Soll', totals.expectedCents, shift.expectedCents)
    verify(label + ' · Abschlusswerte', shift.status === 'open'
      ? shift.closedAt === null && shift.differenceCents === null && shift.countedCents === null
      : !!shift.closedAt && Number.isFinite(Date.parse(shift.closedAt)) && shift.expectedCents !== null
        && shift.countedCents !== null && shift.countedCents >= 0
        && shift.differenceCents === shift.countedCents - totals.expectedCents)
    // Nur vollständige Schichten sind mit einem einzelnen Kalendertag vergleichbar.
    if (started && (ended || (shift.status === 'open' && day(report.generatedAt)))) {
      const byKind = (kind: JournalKind) => rows.filter(e => e.kind === kind)
      compare(label + ' · Bargeld laut Journal', totals.expectedCents, shift.openingCents + sum(rows.map(e => e.cashCents)) - (totals.foreignCents ?? 0))
      compare(label + ' · Einlagen', totals.depositCents, sum(byKind('deposit').map(e => e.cashCents)))
      compare(label + ' · Entnahmen', totals.withdrawalCents, sum(byKind('withdrawal').map(e => -e.cashCents)))
      compare(label + ' · Barverkauf', totals.cashSalesCents, sum(byKind('sale').map(e => e.cashCents - e.tipCents)))
      compare(label + ' · Barstorno', totals.cashRefundCents, sum(byKind('reversal').map(e => e.tipCents - e.cashCents)))
      compare(label + ' · Trinkgeld', totals.tipCents, sum(rows.map(e => e.tipCents)))
      const open = outstanding.filter(r => r.shiftId === shift.shiftId)
      compare(label + ' · offene Kartenerstattungen', shift.openCardRefundCents, sum(open.map(r => -r.cardCents)))
      compare(label + ' · Anzahl offener Erstattungen', shift.openCardRefundCount, open.length, true)
    }
  }
  compare('Trinkgeld laut Journal', report.tipCents, sum(revenueJournal.map(e => e.tipCents)))
  compare('Trinkgeld laut Belegen', report.tipCents, sum(report.receipts.map(r => r.tipCents)))
  const cash = report.payments.find(p => p.method === 'cash')?.totalCents ?? 0
  compare('Bargeldänderung', report.cashFlowCents, cash + report.tipCents + report.depositsCents - report.withdrawalsCents)
  compare('Bargeldänderung laut Journal', report.cashFlowCents, sum(report.journal.map(e => e.cashCents)))
  return checks
}

// ---------------------------------------------------------------------------
// CSV
// ---------------------------------------------------------------------------

export const CSV_BOM = '﻿'
const CSV_SEPARATOR = ';'
const CSV_NEWLINE = '\r\n'

/** Ganze Cent als Dezimalzahl mit Komma ohne Tausendertrennzeichen, z. B. -1234 → „-12,34“. */
export function csvAmount(cents: number): string {
  if (!Number.isSafeInteger(cents)) throw new RangeError('Betrag muss ein ganzzahliger Cent-Wert sein.')
  const abs = BigInt(Math.abs(cents))
  const text = `${abs / 100n},${String(abs % 100n).padStart(2, '0')}`
  return cents < 0 ? `-${text}` : text
}

/**
 * Maskiert ein Textfeld: Anführungszeichen werden verdoppelt und das Feld
 * gequotet, sobald es Trenner, Anführungszeichen, Zeilenumbrüche oder
 * Randleerzeichen enthält. Texte, die eine Tabellenkalkulation als Formel
 * deuten würde, erhalten ein führendes Apostroph.
 */
export function csvText(value: string | null | undefined): string {
  let text = (value ?? '').replace(/\p{Bidi_Control}/gu, '')
  if (/^[=+\-@\t\r]/.test(text)) text = `'${text}`
  if (/[;"\r\n]/.test(text) || text !== text.trim()) {
    return `"${text.replace(/"/g, '""')}"`
  }
  return text
}

/** Rohzelle (bereits sicher formatiert, z. B. Beträge, Zahlen, Referenzen). */
type Cell = { raw: string }
const raw = (value: string | number): Cell => ({ raw: String(value) })
const amount = (cents: number): Cell => raw(csvAmount(cents))

function row(cells: Array<string | Cell>): string {
  return cells.map(cell => typeof cell === 'string' ? csvText(cell) : cell.raw).join(CSV_SEPARATOR)
}

function csvVatRate(rate: number): Cell {
  return raw(rate.toLocaleString('de-AT', { maximumFractionDigits: 2, useGrouping: false }))
}

function csvTime(value: string): string {
  return formatViennaDateTime(value).replace(', ', ' ')
}

/** Dateiname des CSV-Exports. */
export function reportFilename(date: string, end?: string): string {
  if (end && date !== end) return `kassenbericht-${date}_${end}.csv`
  return `tagesbericht-${date}.csv`
}

export function providerTotals(report: DailyReport | null) {
  const sums = new Map<Provider, { sales: number, reversals: number }>()
  for (const receipt of report?.receipts ?? []) {
    if (!receipt.cardCents) continue
    const key = receipt.terminal?.provider ?? 'manual'
    const total = sums.get(key) ?? { sales: 0, reversals: 0 }
    total[receipt.isReversal ? 'reversals' : 'sales'] += receipt.cardCents
    sums.set(key, total)
  }
  return sums.size === 1 && sums.has('manual') ? [] : [...sums]
}

/**
 * Serialisiert den gelieferten Tagesbericht unverändert als CSV
 * (UTF-8 mit BOM, Semikolon, Dezimalkomma, CRLF).
 */
export function dailyReportCsv(report: DailyReport): string {
  const lines: string[] = []
  const blank = () => lines.push('')
  const sumOf = (values: number[]) => values.reduce((total, value) => total + value, 0)

  if (report.endDate && report.date !== report.endDate) lines.push(row(['Kassenbericht', report.date, report.endDate]))
  else lines.push(row(['Tagesbericht', raw(report.date)]))
  if (report.employeeName) lines.push(row(['Auswertung für', report.employeeName]))
  if (Object.keys(report.foreign ?? {}).length) {
    lines.push(row(['Fremdwährung', 'Betrag', 'Gebucht in EUR']))
    for (const [code, h] of Object.entries(report.foreign ?? {})) lines.push(row([code, amount(h.units), amount(h.euroCents)]))
  }
  if (report.drawer) lines.push(row(['Kassenlade', 'Gesamt', raw(String(report.drawer.total)), 'Mit Beleg', raw(String(report.drawer.withSale)), 'Ohne Beleg', raw(String(report.drawer.manual))]))
  if (report.operators) {
    lines.push(row(['Bediener', raw(String(new Set(report.operators.map(p => p.employeeId)).size))]))
    lines.push(row(['Name', 'Verkäufe', 'Umsatz', 'Stornos', 'Stornobetrag']))
    for (const p of report.operators) lines.push(row([p.name, raw(String(p.sales)), amount(p.revenue), raw(String(p.reversals)), amount(p.reversalCents)]))
  }
  for (const [label, items] of [['Warengruppen', report.groups], ['Artikel', report.articles], ['Aktionen', report.bundles], ['Freie Artikel', report.openPrices]] as const) {
    if (!items) continue
    lines.push(row([label, 'Menge', 'Brutto']))
    for (const item of items) lines.push(row([item.name, raw(String(item.quantity)), amount(item.grossCents)]))
  }
  lines.push(row(['Erstellt', csvTime(report.generatedAt)]))
  lines.push(row(['Hinweis', report.fiscal ? 'RKSV · Tagesbericht ab Inbetriebnahme' : 'DEMO – KEIN FISKALBELEG']))
  lines.push(row(['Beträge', 'Euro, Stornos und Entnahmen negativ']))
  blank()

  lines.push(row(['Übersicht', 'Anzahl', 'Betrag']))
  lines.push(row(['Verkäufe', raw(report.sales.count), amount(report.sales.amountCents)]))
  lines.push(row(['Stornos', raw(report.reversals.count), amount(report.reversals.amountCents)]))
  lines.push(row(['Umsatz', raw(''), amount(report.revenueCents)]))
  if (report.tipCents) lines.push(row(['Bartrinkgeld', raw(''), amount(report.tipCents)]))
  lines.push(row(['Kartenerstattungen bestätigt', raw(report.confirmedCardRefunds.length), amount(report.cardRefundsConfirmedCents)]))
  if (report.openCardRefundCents) lines.push(row(['Kartenerstattungen offen', raw(''), amount(report.openCardRefundCents)]))
  blank()

  if (report.confirmedCardRefunds.length) {
    lines.push(row(['Stornobeleg', 'Am Terminal bestätigt', 'Erstattet']))
    for (const c of report.confirmedCardRefunds) lines.push(row([ref.reversal(c.saleId), csvTime(c.confirmedAt), amount(c.amountCents)]))
    blank()
  }
  lines.push(row(['Zahlungsart', 'Verkäufe', 'Stornos', 'Saldo']))
  for (const payment of report.payments) {
    lines.push(row([
      PAYMENT_LABELS[payment.method],
      amount(payment.salesCents),
      amount(payment.reversalCents),
      amount(payment.totalCents),
    ]))
  }
  lines.push(row([
    'Summe',
    amount(sumOf(report.payments.map(payment => payment.salesCents))),
    amount(sumOf(report.payments.map(payment => payment.reversalCents))),
    amount(sumOf(report.payments.map(payment => payment.totalCents))),
  ]))
  blank()

  const providers = providerTotals(report)
  if (providers.length) {
    lines.push(row(['Kartenanbieter', 'Verkäufe', 'Stornos', 'Saldo']))
    for (const [provider, totals] of providers) {
      lines.push(row([providerLabels[provider], amount(totals.sales), amount(totals.reversals), amount(totals.sales + totals.reversals)]))
    }
    blank()
  }

  lines.push(row([
    'USt-Satz %',
    'Netto Verkäufe', 'USt Verkäufe', 'Brutto Verkäufe',
    'Netto Stornos', 'USt Stornos', 'Brutto Stornos',
    'Netto', 'USt', 'Brutto',
  ]))
  const vatParts = ['sales', 'reversals', 'total'] as const
  for (const group of report.vat) {
    lines.push(row([
      csvVatRate(group.vatRate),
      ...vatParts.flatMap(part => [
        amount(group[part].netCents), amount(group[part].vatCents), amount(group[part].grossCents),
      ]),
    ]))
  }
  lines.push(row([
    'Summe',
    ...vatParts.flatMap(part => [
      amount(sumOf(report.vat.map(group => group[part].netCents))),
      amount(sumOf(report.vat.map(group => group[part].vatCents))),
      amount(sumOf(report.vat.map(group => group[part].grossCents))),
    ]),
  ]))
  blank()

  for (const shift of report.shifts) {
    for (const [code, h] of Object.entries(shift.foreign ?? {})) {
      lines.push(row([ref.shift(shift.shiftId), code, 'Soll', amount(h.units), 'Ist', h.countedUnits == null ? '' : amount(h.countedUnits)]))
    }
    for (const [phase, counts] of [['Eröffnung', shift.openingCounts], ['Abschluss', shift.closingCounts]] as const) {
      if (!counts || !Object.keys(counts).length) continue
      lines.push(row(['Münzliste', ref.shift(shift.shiftId), phase, 'Stück', 'Summe']))
      for (const [value, n] of Object.entries(counts).reverse()) {
        lines.push(row(['', '', amount(Number(value)), raw(String(n)), amount(n * Number(value))]))
      }
    }
  }
  if (report.detail === false) {
    lines.push(row(['Geprüfte Belege', raw(String(report.checkedReceipts))]))
    lines.push(row(['Summe Umsatz', amount(report.revenueCents)]))
    lines.push(row(['Summe Bargeldbewegung', amount(report.cashFlowCents)]))
    return CSV_BOM + lines.join(CSV_NEWLINE) + CSV_NEWLINE
  }
  lines.push(row(['Belege']))
  lines.push(row(['Referenz', 'Zeitpunkt', 'Art', 'Bezug', 'Betrag', 'Bar', 'Karte', 'Bartrinkgeld']))
  for (const receipt of report.receipts) {
    lines.push(row([
      raw(receipt.isReversal ? ref.reversal(receipt.saleId) : ref.sale(receipt.saleId)),
      csvTime(receipt.createdAt),
      receipt.isReversal ? 'Storno' : 'Verkauf',
      raw(receipt.reversalOfSaleId === null ? '' : ref.sale(receipt.reversalOfSaleId)),
      amount(receipt.totalCents),
      amount(receipt.cashCents),
      amount(receipt.cardCents), amount(receipt.tipCents),
    ]))
  }
  blank()

  lines.push(row(['Kassenbewegungen']))
  lines.push(row(['Referenz', 'Zeitpunkt', 'Schicht', 'Art', 'Betrag', 'Grund', 'Buchungs-ID']))
  for (const movement of report.movements) {
    lines.push(row([
      raw(ref.movement(movement.movementId)),
      csvTime(movement.createdAt),
      raw(ref.shift(movement.shiftId)),
      MOVEMENT_LABELS[movement.kind],
      amount(movementSignedCents(movement)),
      movement.reason,
      movement.requestId,
    ]))
  }
  blank()

  lines.push(row(['Bargeld', 'Betrag']))
  lines.push(row(['Barumsatz nach Stornos', amount(report.payments.find(p => p.method === 'cash')?.totalCents ?? 0)]))
  if (report.tipCents) lines.push(row(['Bartrinkgeld', amount(report.tipCents)]))
  lines.push(row(['Einlagen', amount(report.depositsCents)]))
  lines.push(row(['Entnahmen', amount(-report.withdrawalsCents)]))
  lines.push(row(['Bargeldänderung', amount(report.cashFlowCents)]))
  blank()

  lines.push(row(['Schichten']))
  lines.push(row(['Referenz', 'Eröffnet', 'Abgeschlossen', 'Anfangsbestand', 'Sollbestand', 'Istbestand', 'Differenz', 'Trinkgeld', 'Kartenerstattungen offen']))
  for (const shift of report.shifts) {
    lines.push(row([
      raw(ref.shift(shift.shiftId)),
      csvTime(shift.openedAt),
      shift.closedAt ? csvTime(shift.closedAt) : 'offen',
      amount(shift.openingCents),
      amount(shift.expectedCents ?? shift.totals.expectedCents),
      raw(shift.countedCents === null ? '' : csvAmount(shift.countedCents)),
      raw(shift.differenceCents === null ? '' : csvAmount(shift.differenceCents)),
      amount(shift.totals.tipCents), amount(shift.openCardRefundCents),
    ]))
  }
  blank()

  lines.push(row(['Journal']))
  lines.push(row(['Journal-Nr.', 'Zeitpunkt', 'Vorgang', 'Referenz', 'Schicht', 'Betrag', 'Bargeld', 'davon Trinkgeld']))
  for (const entry of report.journal) {
    lines.push(row([
      raw(ref.journal(entry.entryId)),
      csvTime(entry.createdAt),
      JOURNAL_LABELS[entry.kind],
      raw(journalReference(entry)),
      raw(entry.shiftId === null ? '' : ref.shift(entry.shiftId)),
      amount(entry.amountCents),
      amount(entry.cashCents), amount(entry.tipCents),
    ]))
  }
  // Anfangs- und Istbestände sind Salden und fließen nicht in die Umsatzsumme ein.
  const revenue = report.journal.filter(entry => entry.kind === 'sale' || entry.kind === 'reversal')
  lines.push(row([
    'Summe Umsatz', raw(''), raw(''), raw(''), raw(''),
    amount(sumOf(revenue.map(entry => entry.amountCents))),
    amount(sumOf(revenue.map(entry => entry.cashCents - entry.tipCents))),
  ]))
  lines.push(row([
    'Summe Bargeldbewegung', raw(''), raw(''), raw(''), raw(''), raw(''),
    amount(sumOf(report.journal.map(entry => entry.cashCents))),
  ]))

  return CSV_BOM + lines.join(CSV_NEWLINE) + CSV_NEWLINE
}

export { formatVatRate }
