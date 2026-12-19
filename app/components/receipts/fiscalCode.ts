import type { FiscalReceipt, FiscalReceiptKind } from './receipt'

/**
 * Lesen und Prüfen des maschinenlesbaren Codes nach der BMF-Detailspezifikation
 * (RKSV, Anlage): `_R1-ATx_Kassen-ID_Belegnummer_Zeit_Betrag-Normal_Betrag-Ermäßigt-1_
 * Betrag-Ermäßigt-2_Betrag-Null_Betrag-Besonders_Umsatzzähler_Zertifikat_Verkettung_Signatur`.
 *
 * Die Oberfläche erzeugt oder verändert den Code nie. Sie prüft nur, ob die
 * gespeicherten Daten in sich stimmig sind, bevor ein Beleg gedruckt werden darf.
 */

/** Signaturwert bei ausgefallener Sicherheitseinrichtung (Klartext vor Base64). */
export const OUTAGE_TEXT = 'Sicherheitseinrichtung ausgefallen'
/** Umsatzzählerfeld eines Stornobelegs: Base64 von „STO“. */
export const STORNO_MARKER = 'U1RP'
/** Umsatzzählerfeld eines Trainingsbelegs: Base64 von „TRA“. */
export const TRAINING_MARKER = 'VFJB'

/** Belegarten mit Betrag 0, die nicht aus einem Verkauf entstehen. */
export const SPECIAL_KINDS: readonly FiscalReceiptKind[] = ['start', 'zero', 'monthly', 'annual', 'closing', 'recovery', 'training']
const ZERO_KINDS: readonly FiscalReceiptKind[] = ['start', 'zero', 'monthly', 'annual', 'closing', 'recovery']

export const FISCAL_KIND_LABELS: Record<FiscalReceiptKind, string> = {
  sale: 'Beleg',
  reversal: 'Stornobeleg',
  training: 'Trainingsbeleg',
  start: 'Startbeleg',
  zero: 'Nullbeleg',
  monthly: 'Monatsbeleg',
  annual: 'Jahresbeleg',
  closing: 'Schlussbeleg',
  recovery: 'Sammelbeleg',
}

export type FiscalCode = {
  /** z. B. „R1-AT1“. */
  suite: string
  registerId: string
  receiptId: string
  /** Belegzeit in Ortszeit, YYYY-MM-DDThh:mm:ss. */
  localTime: string
  /** Beträge Normal, Ermäßigt-1, Ermäßigt-2, Null, Besonders in Cent. */
  amountsCents: [number, number, number, number, number]
  turnover: 'storno' | 'training' | 'encrypted'
  certificateSerial: string
  chainValue: string
  /** true, wenn die Signatur der Ausfalltext ist. */
  outage: boolean
}

const BASE64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/
const TOKEN = /^[\x21-\x5e\x60-\x7e]{1,64}$/ // druckbares ASCII ohne „_“
const AMOUNT = /^(-?)(0|[1-9]\d{0,15}),(\d{2})$/
const LOCAL_TIME = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})$/

function decodeBase64(value: string): string | null {
  if (!value || !BASE64.test(value)) return null
  try {
    return atob(value)
  } catch {
    return null
  }
}

function parseAmount(value: string): number | null {
  const match = AMOUNT.exec(value)
  if (!match) return null
  const cents = Number(match[2]) * 100 + Number(match[3])
  return Number.isSafeInteger(cents) ? (match[1] ? -cents : cents) : null
}

function validLocalTime(value: string): boolean {
  const match = LOCAL_TIME.exec(value)
  if (!match) return false
  const [year, month, day, hour, minute, second] = match.slice(1).map(Number) as [number, number, number, number, number, number]
  const date = new Date(Date.UTC(year, month - 1, day, hour, minute, second))
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day
    && hour < 24 && minute < 60 && second < 60
}

/** Zerlegt den Code streng. Liefert eine Fehlermeldung statt eines Teilergebnisses. */
export function parseFiscalCode(code: string): FiscalCode | string {
  if (typeof code !== 'string' || !code.startsWith('_')) return 'Der Code muss mit „_“ beginnen.'
  const fields = code.slice(1).split('_')
  if (fields.length !== 13) return `13 Felder erwartet, ${fields.length} gefunden.`
  const [suite, registerId, receiptId, localTime, ...rest] = fields as [string, string, string, string, ...string[]]
  if (!/^R1-AT\d{1,3}$/.test(suite)) return 'Unbekannte Signatursuite.'
  if (!TOKEN.test(registerId)) return 'Kassen-ID im Code ungültig.'
  if (!TOKEN.test(receiptId)) return 'Belegnummer im Code ungültig.'
  if (!validLocalTime(localTime)) return 'Belegzeit im Code ungültig.'
  const amounts = rest.slice(0, 5).map(parseAmount)
  if (amounts.some(amount => amount === null)) return 'Betrag im Code ungültig.'
  const [turnover, certificateSerial, chainValue, signature] = rest.slice(5) as [string, string, string, string]
  if (decodeBase64(turnover) === null) return 'Umsatzzähler im Code ungültig.'
  if (!TOKEN.test(certificateSerial)) return 'Zertifikat-Seriennummer im Code ungültig.'
  if (decodeBase64(chainValue)?.length !== 8) return 'Verkettungswert im Code ungültig.'
  const signatureText = decodeBase64(signature)
  if (!signatureText) return 'Signatur im Code fehlt oder ist ungültig.'
  return {
    suite,
    registerId,
    receiptId,
    localTime,
    amountsCents: amounts as FiscalCode['amountsCents'],
    turnover: turnover === STORNO_MARKER ? 'storno' : turnover === TRAINING_MARKER ? 'training' : 'encrypted',
    certificateSerial,
    chainValue,
    outage: signatureText === OUTAGE_TEXT,
  }
}

const viennaParts = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Europe/Vienna',
  year: 'numeric',
  month: '2-digit',
  day: '2-digit',
  hour: '2-digit',
  minute: '2-digit',
  second: '2-digit',
  hourCycle: 'h23',
})

/** ISO-Zeitpunkt als Wiener Ortszeit im Codeformat YYYY-MM-DDThh:mm:ss. */
export function viennaCodeTime(iso: string): string | null {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return null
  const part = Object.fromEntries(viennaParts.formatToParts(date).map(entry => [entry.type, entry.value]))
  return `${part.year}-${part.month}-${part.day}T${part.hour}:${part.minute}:${part.second}`
}

export type FiscalCheck = { ok: true, code: FiscalCode } | { ok: false, problems: string[] }

/** Erwartung aus dem Verkauf, zu dem der Fiskalbeleg gehört. */
export type FiscalExpectation = {
  /** Erlaubte Belegarten. */
  kinds: readonly FiscalReceiptKind[]
  /** Gespeicherter Belegbetrag in Cent; muss der Summe der Beträge im Code entsprechen. */
  totalCents?: number
}

/**
 * Prüft einen gespeicherten Fiskalbeleg auf Vollständigkeit und Stimmigkeit
 * mit seinem Code. Nur bei ok darf er als Fiskalbeleg gedruckt werden.
 */
export function checkFiscalReceipt(fiscal: FiscalReceipt | null | undefined, expected: FiscalExpectation): FiscalCheck {
  if (!fiscal || typeof fiscal !== 'object') return { ok: false, problems: ['Fiskaldaten fehlen.'] }
  const problems: string[] = []
  if (!expected.kinds.includes(fiscal.kind)) problems.push('Belegart passt nicht zu diesem Beleg.')
  if (typeof fiscal.receiptId !== 'string' || !fiscal.receiptId) problems.push('Fiskalische Belegnummer fehlt.')
  if (typeof fiscal.registerId !== 'string' || !fiscal.registerId) problems.push('Kassen-ID fehlt.')
  const time = typeof fiscal.issuedAt === 'string' ? viennaCodeTime(fiscal.issuedAt) : null
  if (!time) problems.push('Belegzeitpunkt fehlt oder ist ungültig.')
  if (typeof fiscal.signatureFailed !== 'boolean') problems.push('Signaturstatus fehlt.')
  if (typeof fiscal.qrPayload !== 'string' || !fiscal.qrPayload) {
    problems.push('Maschinenlesbarer Code fehlt.')
    return { ok: false, problems }
  }
  const code = parseFiscalCode(fiscal.qrPayload)
  if (typeof code === 'string') {
    problems.push(code)
    return { ok: false, problems }
  }
  if (code.registerId !== fiscal.registerId) problems.push('Kassen-ID weicht vom Code ab.')
  if (code.receiptId !== fiscal.receiptId) problems.push('Belegnummer weicht vom Code ab.')
  if (time && code.localTime !== time) problems.push('Belegzeit weicht vom Code ab.')
  if (code.outage !== fiscal.signatureFailed) problems.push('Signaturstatus weicht vom Code ab.')
  if ((fiscal.kind === 'reversal') !== (code.turnover === 'storno')) problems.push('Storno-Kennzeichen im Code passt nicht zur Belegart.')
  if ((fiscal.kind === 'training') !== (code.turnover === 'training')) problems.push('Trainings-Kennzeichen im Code passt nicht zur Belegart.')
  const sum = code.amountsCents.reduce((total, amount) => total + amount, 0)
  if (ZERO_KINDS.includes(fiscal.kind) && code.amountsCents.some(amount => amount !== 0)) {
    problems.push('Nullbeleg enthält Beträge.')
  }
  if (expected.totalCents !== undefined && sum !== expected.totalCents) problems.push('Betrag im Code weicht vom Beleg ab.')
  return problems.length ? { ok: false, problems } : { ok: true, code }
}

/** Erlaubte Fiskalbelegarten zu einem gespeicherten Verkauf. */
export function saleFiscalKinds(isReversal: boolean): readonly FiscalReceiptKind[] {
  return isReversal ? ['reversal'] : ['sale', 'training']
}
