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
    + totals.cashSalesCents - totals.cashRefundCents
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

export type ReportCheck = { ok: boolean, label: string, expectedCents: number, actualCents: number, count?: boolean }

/**
 * Gleicht die gelieferten Summen untereinander und mit dem Journal ab. Die
 * Anzeige verwendet weiterhin unverändert die gelieferten Werte.
 */
export function reportChecks(report: DailyReport): ReportCheck[] {
  const sum = (values: number[]) => values.reduce((total, value) => total + value, 0)
  const revenueJournal = report.journal.filter(entry => entry.kind === 'sale' || entry.kind === 'reversal')
  const checks: Array<Omit<ReportCheck, 'ok'>> = [
    {
      label: 'Verkäufe + Stornos = Umsatz',
      expectedCents: report.netCents,
      actualCents: report.sales.amountCents + report.reversals.amountCents,
    },
    {
      label: 'Zahlungsarten = Umsatz',
      expectedCents: report.netCents,
      actualCents: sum(report.payments.map(payment => payment.totalCents)),
    },
    {
      label: 'USt-Gruppen brutto = Umsatz',
      expectedCents: report.netCents,
      actualCents: sum(report.vat.map(group => group.total.grossCents)),
    },
    {
      label: 'Belege = Umsatz',
      expectedCents: report.netCents,
      actualCents: sum(report.receipts.map(receipt => receipt.totalCents)),
    },
    {
      label: 'Journal (Verkäufe und Stornos) = Umsatz',
      expectedCents: report.netCents,
      actualCents: sum(revenueJournal.map(entry => entry.amountCents)),
    },
    {
      label: 'Anzahl Belege im Journal',
      expectedCents: report.sales.count + report.reversals.count,
      actualCents: revenueJournal.length,
      count: true,
    },
  ]
  return checks.map(check => ({ ...check, ok: check.expectedCents === check.actualCents }))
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
export function reportFilename(date: string): string {
  return `tagesbericht-${date}.csv`
}

/**
 * Serialisiert den gelieferten Tagesbericht unverändert als CSV
 * (UTF-8 mit BOM, Semikolon, Dezimalkomma, CRLF).
 */
export function dailyReportCsv(report: DailyReport): string {
  const lines: string[] = []
  const blank = () => lines.push('')
  const sumOf = (values: number[]) => values.reduce((total, value) => total + value, 0)

  lines.push(row(['Tagesbericht', raw(report.date)]))
  lines.push(row(['Erstellt', csvTime(report.generatedAt)]))
  lines.push(row(['Hinweis', 'DEMO – KEIN FISKALBELEG']))
  lines.push(row(['Beträge', 'Euro, Stornos und Entnahmen negativ']))
  blank()

  lines.push(row(['Übersicht', 'Anzahl', 'Betrag']))
  lines.push(row(['Verkäufe', raw(report.sales.count), amount(report.sales.amountCents)]))
  lines.push(row(['Stornos', raw(report.reversals.count), amount(report.reversals.amountCents)]))
  lines.push(row(['Umsatz', raw(''), amount(report.netCents)]))
  if (report.openCardRefundCents) lines.push(row(['Kartenerstattungen offen', raw(''), amount(report.openCardRefundCents)]))
  blank()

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

  lines.push(row(['Belege']))
  lines.push(row(['Referenz', 'Zeitpunkt', 'Art', 'Bezug', 'Betrag', 'Bar', 'Karte']))
  for (const receipt of report.receipts) {
    lines.push(row([
      raw(receipt.isReversal ? ref.reversal(receipt.saleId) : ref.sale(receipt.saleId)),
      csvTime(receipt.createdAt),
      receipt.isReversal ? 'Storno' : 'Verkauf',
      raw(receipt.reversalOfSaleId === null ? '' : ref.sale(receipt.reversalOfSaleId)),
      amount(receipt.totalCents),
      amount(receipt.cashCents),
      amount(receipt.cardCents),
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

  lines.push(row(['Schichten']))
  lines.push(row(['Referenz', 'Eröffnet', 'Abgeschlossen', 'Anfangsbestand', 'Sollbestand', 'Istbestand', 'Differenz']))
  for (const shift of report.shifts) {
    lines.push(row([
      raw(ref.shift(shift.shiftId)),
      csvTime(shift.openedAt),
      shift.closedAt ? csvTime(shift.closedAt) : 'offen',
      amount(shift.openingCents),
      amount(shift.expectedCents ?? shift.totals.expectedCents),
      raw(shift.countedCents === null ? '' : csvAmount(shift.countedCents)),
      raw(shift.differenceCents === null ? '' : csvAmount(shift.differenceCents)),
    ]))
  }
  blank()

  lines.push(row(['Journal']))
  lines.push(row(['Journal-Nr.', 'Zeitpunkt', 'Vorgang', 'Referenz', 'Schicht', 'Betrag', 'Bargeld']))
  for (const entry of report.journal) {
    lines.push(row([
      raw(ref.journal(entry.entryId)),
      csvTime(entry.createdAt),
      JOURNAL_LABELS[entry.kind],
      raw(journalReference(entry)),
      raw(entry.shiftId === null ? '' : ref.shift(entry.shiftId)),
      amount(entry.amountCents),
      amount(entry.cashCents),
    ]))
  }
  // Anfangs- und Istbestände sind Salden und fließen nicht in die Umsatzsumme ein.
  const revenue = report.journal.filter(entry => entry.kind === 'sale' || entry.kind === 'reversal')
  lines.push(row([
    'Summe Umsatz', raw(''), raw(''), raw(''), raw(''),
    amount(sumOf(revenue.map(entry => entry.amountCents))),
    amount(sumOf(revenue.map(entry => entry.cashCents))),
  ]))
  lines.push(row([
    'Summe Bargeldbewegung', raw(''), raw(''), raw(''), raw(''), raw(''),
    amount(sumOf(report.journal.map(entry => entry.cashCents))),
  ]))

  return CSV_BOM + lines.join(CSV_NEWLINE) + CSV_NEWLINE
}

export { formatVatRate }
