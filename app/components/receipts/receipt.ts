import { calculateLineTotalCents, type Payment, type ProductExtra, type SaleLine, type VatBreakdown } from '../../domain/register'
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
  const lines = (sale.lines as readonly StoredSaleLine[]).map(line => ({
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
