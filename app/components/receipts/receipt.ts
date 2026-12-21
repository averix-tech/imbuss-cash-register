import { foreignText } from '../../domain/currency'
import { providerLabels } from '../payments/types'
import { checkFiscalReceipt, saleFiscalKinds } from './fiscalCode'
import type { Settings } from '../operations/types'
import { formatEuro, calculateLineTotalCents, type Payment, type ProductExtra, type SaleLine, type VatBreakdown } from '../../domain/register'
import type { SaleRecord } from '../register/types'

/** Betriebsdaten im Belegkopf. */
export type ReceiptBusiness = {
  name: string
  address: string
  registerId: string
}

/**
 * Belegart eines RKSV-Belegs. start, zero, monthly, annual und recovery
 * (Sammelbeleg nach Signaturausfall) sind Nullbelege mit Betrag 0.
 */
export type FiscalReceiptKind = 'sale' | 'reversal' | 'training' | 'start' | 'zero' | 'monthly' | 'annual' | 'recovery' | 'closing'

/**
 * Vom Backend signiert gespeicherter Fiskalbeleg. qrPayload ist der vollständige
 * maschinenlesbare Code (Nutzdaten und Signatur) und wird unverändert als
 * QR-Code gedruckt.
 */
export type FiscalReceipt = {
  period?: string | null
  replaces?: string | null
  kind: FiscalReceiptKind
  /** Fiskalische Belegnummer. */
  receiptId: string
  /** Kassenidentifikationsnummer. */
  registerId: string
  /** ISO-Zeitpunkt (UTC) der Belegerstellung. */
  issuedAt: string
  qrPayload: string
  /** true, wenn der Beleg mit „Sicherheitseinrichtung ausgefallen“ erstellt wurde. */
  signatureFailed: boolean
}

/**
 * original: erster Kundenbeleg; copy: Kundenbeleg-Nachdruck; kitchen: erster Küchenbon
 * nach dem Verkauf; kitchen-copy: Küchenbon-Nachdruck aus dem Verlauf.
 */
export type ReceiptMode = 'original' | 'copy' | 'kitchen' | 'kitchen-copy'

/** Suchanfrage aus dem Verkaufsverlauf; Datum im Format YYYY-MM-DD, leer = alle. */
export type HistorySearch = { number: string, date: string, amountCents?: number, timeFrom?: string, timeTo?: string }

/** Anforderung eines Nachdrucks oder Küchenbons aus dem Verlauf. */
export type ReceiptRequest = { saleId: number, mode: 'copy' | 'kitchen-copy' }

/**
 * Vom Backend gespeicherte Position. Die Beträge wurden beim Verkauf festgeschrieben
 * und sind bei Stornobelegen bereits negativ.
 */
export type StoredSaleLine = SaleLine & {
  grossCents?: number
  discountCents?: number
  discountedGrossCents?: number
}

/** Gespeicherter Zahlungsanteil inklusive festgeschriebenem Rückgeld. */
export type StoredPayment = Payment & {
  changeCents?: number
}

export type ReceiptLine = {
  bundleName?: string
  lineId: string
  quantity: number
  name: string
  unitPriceCents: number
  amountCents: number
  vatRate: number
  extras: readonly ProductExtra[]
  note: string
}

export type ReceiptPayment = {
  method: Payment['method']
  amountCents: number
  tenderedCents: number
  changeCents: number
  confirmed: boolean
}

export type ReceiptModel = {
  receiptNumber: number
  isReversal: boolean
  reversalOfSaleId: number | null
  reversalReason: string | null
  isCopy: boolean
  issuedAt: string
  lines: ReceiptLine[]
  subtotalCents: number
  discountCents: number
  totalCents: number
  tipCents: number
  cashCents: number
  cardCents: number
  tenderedCents: number
  changeCents: number
  payments: ReceiptPayment[]
  vatBreakdown: VatBreakdown[]
  orderNote: string
}

const viennaReceiptTime = new Intl.DateTimeFormat('de-AT', {
  timeZone: 'Europe/Vienna',
  day: '2-digit',
  month: '2-digit',
  year: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hourCycle: 'h23',
})

/** Belegzeit in Wiener Ortszeit, z. B. „19.12.2026, 12:30:05“. */
export function formatReceiptTime(value: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return viennaReceiptTime.format(date)
}

/** Steuersatz in österreichischer Schreibweise, z. B. „4,9 %“. */
export function formatVatRate(rate: number): string {
  return `${rate.toLocaleString('de-AT', { maximumFractionDigits: 2 })} %`
}

/** Erkennt Küchenbons, gleich ob erster Bon oder Nachdruck. */
export function isKitchenMode(mode: ReceiptMode): boolean {
  return mode === 'kitchen' || mode === 'kitchen-copy'
}

/**
 * Normalisiert eine eingegebene Belegreferenz auf die reine Nummer. Akzeptiert
 * „12“, „Nr. 12“ sowie die Bericht- und CSV-Referenzen „V-12“ (Verkauf) und
 * „S-12“ (Storno). Verkäufe und Stornos teilen sich einen Nummernkreis.
 * Liefert null bei ungültiger Eingabe und '' bei leerer Eingabe.
 */
export function normalizeReceiptReference(value: string): string | null {
  const trimmed = value.trim()
  if (!trimmed) return ''
  const match = /^(?:Nr\.?\s*|[VS]\s*-\s*)?([1-9]\d{0,15})$/i.exec(trimmed)
  return match ? match[1]! : null
}

/** Entfernt Bidi-Steuerzeichen, damit gespeicherte Texte den Beleg nicht umordnen. */
export function receiptText(value: string | null | undefined): string {
  return (value ?? '').replace(/\p{Bidi_Control}/gu, '')
}

function storedLineAmount(line: StoredSaleLine, sign: 1 | -1): number {
  if (Number.isSafeInteger(line.grossCents)) return line.grossCents as number
  // Ältere Datensätze ohne Positionsbetrag: aus dem beim Verkauf gespeicherten
  // Einzelpreis und den gespeicherten Extras – nie aus dem aktuellen Sortiment.
  return sign * calculateLineTotalCents(line)
}

/**
 * Baut den Beleginhalt ausschließlich aus dem gespeicherten Verkauf. Beträge,
 * Steuern und Zahlungen werden übernommen, nicht neu berechnet.
 */
export function buildReceipt(sale: SaleRecord, mode: ReceiptMode): ReceiptModel {
  const isReversal = sale.isReversal === true
  const sign: 1 | -1 = isReversal ? -1 : 1
  const lines = (sale.lines as readonly StoredSaleLine[]).map((line, index) => ({
    ...(line.bundleInstance && line.bundleInstance !== sale.lines[index - 1]?.bundleInstance && { bundleName: line.bundleName }),
    lineId: line.lineId,
    quantity: line.quantity,
    name: receiptText(line.name),
    unitPriceCents: line.unitPriceCents,
    amountCents: storedLineAmount(line, sign),
    vatRate: line.vatRate,
    extras: line.extras.map(extra => ({ ...extra, name: receiptText(extra.name) })),
    note: receiptText(line.note).trim(),
  }))
  const discountCents = sale.discountCents ?? 0
  const subtotalCents = lines.reduce((sum, line) => sum + line.amountCents, 0)
  const payments = (sale.payments as readonly StoredPayment[]).map(payment => ({
    method: payment.method,
    amountCents: payment.amountCents,
    tenderedCents: payment.tenderedCents,
    changeCents: Number.isSafeInteger(payment.changeCents)
      ? payment.changeCents as number
      : payment.method === 'cash' ? payment.tenderedCents - payment.amountCents - (payment.tipCents ?? 0) : 0,
    confirmed: payment.confirmed,
  }))
  const cash = payments.filter(payment => payment.method === 'cash')
  return {
    receiptNumber: sale.saleId,
    isReversal,
    reversalOfSaleId: sale.reversalOfSaleId ?? null,
    reversalReason: sale.reversalReason ? receiptText(sale.reversalReason) : null,
    isCopy: mode === 'copy' || mode === 'kitchen-copy',
    issuedAt: formatReceiptTime(sale.createdAt),
    lines,
    subtotalCents,
    // Gespeicherter Rabatt ist positiv bei Verkäufen und negativ bei Stornos.
    discountCents,
    totalCents: sale.totalCents,
    tipCents: sale.payments.reduce((sum, p) => sum + (p.tipCents ?? 0), 0),
    cashCents: cash.reduce((sum, payment) => sum + payment.amountCents, 0),
    cardCents: payments
      .filter(payment => payment.method === 'card')
      .reduce((sum, payment) => sum + payment.amountCents, 0),
    tenderedCents: cash.reduce((sum, payment) => sum + payment.tenderedCents, 0),
    changeCents: sale.changeCents ?? cash.reduce((sum, payment) => sum + payment.changeCents, 0),
    payments,
    vatBreakdown: [...(sale.vatBreakdown ?? [])].sort((a, b) => b.vatRate - a.vatRate),
    orderNote: receiptText(sale.note).trim(),
  }
}

export type PrintRow =
  | { type: 'text', text: string, bold?: boolean, center?: boolean, double?: boolean }
  | { type: 'pair', left: string, right: string }
  | { type: 'rule' | 'feed' }

export class PrintDocument {
  rows: PrintRow[] = []

  text(value: string, options: { bold?: boolean, center?: boolean, double?: boolean } = {}) {
    const limit = options.double ? 24 : 48
    for (const line of receiptText(value).split('\n')) {
      const points = Array.from(line.trim())
      do {
        this.rows.push({ type: 'text', text: points.splice(0, limit).join(''), ...options })
      } while (points.length)
    }
  }

  pair(left: string, right: string) {
    if (left.length + right.length >= 48 || left.includes('\n')) {
      this.text(left)
      this.text(right)
    } else this.rows.push({ type: 'pair', left, right })
  }

  rule() { this.rows.push({ type: 'rule' }) }
}

export function receiptRows(sale: SaleRecord & { business: ReceiptBusiness }, mode: ReceiptMode): PrintRow[] {
  const document = new PrintDocument()
  const receipt = buildReceipt(sale, mode)
  const { business, fiscal } = sale
  if (fiscal && !checkFiscalReceipt(fiscal, { kinds: saleFiscalKinds(sale.isReversal), totalCents: sale.totalCents }).ok) {
    throw new Error('Fiskalbeleg konnte nicht geprüft werden.')
  }
  const kitchen = isKitchenMode(mode)
  const heading = { center: true, bold: true, double: true }
  if (receipt.isCopy) document.text(kitchen ? 'NACHDRUCK' : 'KOPIE', heading)
  if (kitchen) {
    document.text('KÜCHENBON', heading)
    document.text('Kein Kundenbeleg', { center: true })
    if (sale.isReversed || sale.isReversal) document.text('STORNIERT – NICHT ZUBEREITEN', { bold: true })
  } else {
    document.text(business.name, heading)
    document.text(business.address, { center: true })
    if (!fiscal) document.text('DEMO – KEIN FISKALBELEG', { bold: true, center: true })
    if (fiscal?.signatureFailed) document.text('Sicherheitseinrichtung ausgefallen', { bold: true })
    if (fiscal) document.pair('Beleg-Nr.', fiscal.receiptId)
  }
  document.pair('Kasse', fiscal?.registerId ?? business.registerId)
  document.pair('Vorgang Nr. ' + receipt.receiptNumber, fiscal ? formatReceiptTime(fiscal.issuedAt) : receipt.issuedAt)
  if (!kitchen && sale.employeeName) document.text('Bediener: ' + sale.employeeName)
  if (receipt.isReversal) {
    document.text('STORNO zu Nr. ' + receipt.reversalOfSaleId, { bold: true })
    document.text('Grund: ' + (receipt.reversalReason ?? '–'))
  }
  document.rule()
  for (const line of receipt.lines) {
    if (line.bundleName) document.text(line.bundleName, { bold: true })
    if (kitchen) document.text(line.quantity + ' × ' + line.name, { bold: true })
    else {
      document.pair(line.name, formatEuro(line.amountCents))
      document.pair((receipt.isReversal ? '-' : '') + line.quantity + ' × ' + formatEuro(line.unitPriceCents), 'USt ' + formatVatRate(line.vatRate))
    }
    for (const extra of line.extras) {
      document.text('+ ' + extra.name + (kitchen ? '' : ' (' + formatEuro(extra.priceCents) + ' je Stk.)'))
    }
    if (line.note) document.text('Hinweis: ' + line.note, { bold: true })
  }
  if (receipt.orderNote) document.text('Bestellung: ' + receipt.orderNote, { bold: true })
  if (kitchen) {
    document.text(receipt.lines.length + ' Positionen · ' + (receipt.lines.filter(l => l.note).length + Number(!!receipt.orderNote)) + ' Hinweise')
    return document.rows
  }
  document.rule()
  if (receipt.discountCents) {
    document.pair('Zwischensumme', formatEuro(receipt.subtotalCents))
    document.pair('Rabatt', formatEuro(-receipt.discountCents))
  }
  document.text((sale.isReversal ? 'STORNO ' : '') + 'GESAMT ' + formatEuro(receipt.totalCents), heading)
  if (receipt.cashCents) document.pair(sale.isReversal ? 'Bar ausgezahlt' : 'Bar', formatEuro(receipt.cashCents))
  for (const payment of sale.payments) if (payment.foreign) document.text(foreignText(payment.foreign))
  if (receipt.tipCents) {
    document.pair('Bartrinkgeld', formatEuro(receipt.tipCents))
    document.pair('Bar inkl. Trinkgeld', formatEuro(receipt.cashCents + receipt.tipCents))
  }
  if (receipt.cardCents) {
    document.pair(sale.isReversal ? 'Kartenerstattung' : 'Karte/Bankomat', formatEuro(receipt.cardCents))
    if (sale.terminal) document.text(providerLabels[sale.terminal.provider] + ' ' + sale.terminal.reference)
    if (sale.isReversal) document.text(receipt.payments.some(p => p.method === 'card' && !p.confirmed)
      ? 'Erstattung noch nicht bestätigt' : 'Erstattung bestätigt')
  }
  if (!sale.isReversal && receipt.cashCents) {
    document.pair('Gegeben', formatEuro(receipt.tenderedCents))
    document.pair('Rückgeld', formatEuro(receipt.changeCents))
  }
  document.rule()
  for (const group of receipt.vatBreakdown) {
    document.pair('Netto ' + formatVatRate(group.vatRate), formatEuro(group.netCents))
    document.pair('USt ' + formatVatRate(group.vatRate), formatEuro(group.vatCents))
    document.pair('Brutto ' + formatVatRate(group.vatRate), formatEuro(group.grossCents))
  }
  return document.rows
}

export function automaticJobs(settings: Settings, sale: Pick<SaleRecord, 'payments' | 'totalCents' | 'isReversal'>): ReceiptMode[] {
  if (settings.receiptPrint !== 'direct') return []
  const jobs: ReceiptMode[] = []
  const rule = settings.automatic ?? 'always'
  if (rule === 'always'
    || (rule === 'fromAmount' && Math.abs(sale.totalCents) >= (settings.minCents ?? Infinity))
    || (rule === 'byMethod' && sale.payments.some(p => settings[p.method]))) jobs.push('original')
  if (!sale.isReversal && settings.kitchen === 'always') jobs.push('kitchen')
  return jobs
}
