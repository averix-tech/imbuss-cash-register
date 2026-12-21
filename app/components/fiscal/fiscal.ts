import { formatIsoDate, formatViennaDateTime, isIsoDate } from '../operations/operations'
import type { FiscalBusiness, FiscalReceiptKind, FiscalStatus, SpecialReceiptKind } from './types'

/** Schritte der geführten Inbetriebnahme in der vorgeschriebenen Reihenfolge. */
export type SetupStepId = 'business' | 'signer' | 'aes' | 'start' | 'registration' | 'verification'

export type SetupStep = { id: SetupStepId, title: string, hint: string, done: boolean }

export const RECEIPT_LABELS: Record<FiscalReceiptKind, string> = {
  start: 'Startbeleg',
  normal: 'Barumsatz',
  cancellation: 'Stornobeleg',
  training: 'Trainingsbeleg',
  zero: 'Nullbeleg',
  monthly: 'Monatsbeleg',
  annual: 'Jahresbeleg',
  collective: 'Sammelbeleg',
  closing: 'Schlussbeleg',
}

export const SPECIAL_RECEIPTS: Array<{ kind: SpecialReceiptKind, title: string, hint: string }> = [
  { kind: 'zero', title: 'Nullbeleg', hint: 'Signierter Beleg über 0,00 € zur Kontrolle der Signatur.' },
  { kind: 'training', title: 'Trainingsbeleg', hint: 'Übungsumsatz 1,00 € mit 10 % USt. Zähler bleibt unverändert.' },
  { kind: 'monthly', title: 'Monatsbeleg', hint: 'Zwischenstand des Umsatzzählers zum Monatsende (§ 8 Abs. 2).' },
  { kind: 'annual', title: 'Jahresbeleg', hint: 'Monatsbeleg zum Jahresende: ausdrucken, prüfen, aufbewahren (§ 8 Abs. 3).' },
]

/** Stunden, ab denen ein Ausfall laut BMF-Erlass als nicht nur vorübergehend gilt. */
export const OUTAGE_REPORT_HOURS = 48
/** Tage, nach denen das DEP spätestens wieder extern gesichert sein soll (vierteljährlich, § 7 Abs. 3). */
export const DEP_BACKUP_DAYS = 90

/** Kassenidentifikationsnummer: 1–40 Zeichen, ohne „_“, da dieses im maschinenlesbaren Code trennt. */
export function registerIdError(value: string): string | null {
  const id = value.trim()
  if (!id) return 'Bitte eine Kassen-ID eingeben.'
  if (id.length > 40) return 'Höchstens 40 Zeichen.'
  if (!/^[A-Za-z0-9][A-Za-z0-9.-]*$/.test(id)) {
    return 'Nur Buchstaben, Ziffern, Punkt und Bindestrich; kein Unterstrich, kein Leerzeichen.'
  }
  return null
}

/** Signaturgeräte, deren Karte eine PIN braucht (A-Trust a.sign RK CHIP). */
export const PIN_SIGNERS: readonly string[] = ['atrust']

export function needsCardPin(signerId: string | null | undefined): boolean {
  return !!signerId && PIN_SIGNERS.includes(signerId)
}

/**
 * true, wenn die eingerichtete Signaturkarte eine PIN braucht, aber keine
 * geprüfte PIN verfügbar ist (z. B. nach einem Neustart bei reiner
 * Sitzungsspeicherung). Ohne PIN kann die Kasse nicht signieren.
 */
export function cardPinMissing(status: FiscalStatus): boolean {
  return needsCardPin(status.signer?.optionId) && !status.cardPin?.configured
}

/** Karten-PIN: genau vier oder sechs ASCII-Ziffern, führende Nullen erlaubt. */
export function isCardPin(value: string): boolean {
  return /^(?:[0-9]{4}|[0-9]{6})$/.test(value)
}

/** Fehlertext für eine begonnene Eingabe; null, solange die Eingabe noch gültig werden kann. */
export function cardPinInputError(value: string): string | null {
  if (!value || isCardPin(value)) return null
  if (/[^0-9]/.test(value)) return 'Nur Ziffern 0–9 eingeben.'
  if (value.length > 6) return 'Höchstens 6 Ziffern.'
  return null
}

/** Steuernummer im Format 12-345/6789 oder UID ATU12345678. */
export function taxNumberError(value: string): string | null {
  const tax = value.trim().replace(/\s+/g, '')
  if (!tax) return 'Bitte Steuernummer oder UID eingeben.'
  if (/^ATU\d{8}$/i.test(tax) || /^\d{2}-?\d{3}\/\d{4}$/.test(tax)) return null
  return 'Format: 12-345/6789 oder ATU12345678.'
}

export function businessErrors(business: FiscalBusiness, registerId: string) {
  return {
    name: business.name.trim() ? null : 'Bitte den Betriebsnamen eingeben.',
    address: business.address.trim() ? null : 'Bitte die Anschrift eingeben.',
    taxNumber: taxNumberError(business.taxNumber),
    registerId: registerIdError(registerId),
  }
}

/** Leitet den Einrichtungsfortschritt ausschließlich aus dem Backend-Status ab. */
export function setupSteps(status: FiscalStatus): SetupStep[] {
  return [
    {
      id: 'business',
      title: 'Betriebsdaten & Kassen-ID',
      hint: 'Name, Anschrift, Steuernummer und eindeutige Kassenidentifikationsnummer.',
      done: !!status.business && !!status.registerId,
    },
    {
      id: 'signer',
      title: 'Signaturgerät & Zertifikat',
      hint: 'Signaturkarte einstecken, PIN eingeben und Zertifikat prüfen.',
      // Ohne geprüfte Karten-PIN kann weder der Startbeleg noch seine Prüfung signiert werden.
      done: status.signer?.state === 'ok' && !!status.signer.certificateSerial && !cardPinMissing(status),
    },
    {
      id: 'aes',
      title: 'AES-Schlüssel & Prüfwert',
      hint: 'Schlüssel für den Umsatzzähler erzeugen.',
      done: !!status.aesChecksum,
    },
    {
      id: 'start',
      title: 'Startbeleg',
      hint: 'Signierter Beleg über 0,00 € (§ 6 Abs. 1).',
      done: !!status.startReceipt,
    },
    {
      id: 'registration',
      title: 'FinanzOnline-Registrierung',
      hint: 'Signaturerstellungseinheit und Kasse binnen einer Woche melden (§§ 6 Abs. 3, 16).',
      done: !!status.registration,
    },
    {
      id: 'verification',
      title: 'Startbeleg prüfen',
      hint: 'Prüfung mit der BMF-Belegcheck-App protokollieren (§ 6 Abs. 4).',
      done: status.startVerification?.result === 'ok',
    },
  ]
}

/** Erster offener Schritt; bei vollständiger Einrichtung null. */
export function currentStep(status: FiscalStatus): SetupStepId | null {
  return setupSteps(status).find(step => !step.done)?.id ?? null
}

/** Ganze Stunden seit einem ISO-Zeitpunkt (nie negativ). */
export function hoursSince(iso: string, now: Date = new Date()): number {
  const start = Date.parse(iso)
  if (Number.isNaN(start)) return 0
  return Math.max(0, Math.floor((now.getTime() - start) / 3_600_000))
}

export function formatDuration(hours: number): string {
  if (hours < 1) return 'unter 1 Stunde'
  if (hours < 48) return hours === 1 ? '1 Stunde' : `${hours} Stunden`
  const days = Math.floor(hours / 24)
  const rest = hours % 24
  return `${days} Tage${rest ? ` ${rest} Std.` : ''}`
}

/** Frühester Zeitpunkt, ab dem der Ausfall gemeldet werden muss. */
export function outageReportFrom(since: string): string | null {
  const start = Date.parse(since)
  if (Number.isNaN(start)) return null
  return new Date(start + OUTAGE_REPORT_HOURS * 3_600_000).toISOString()
}

/** Registrierungsfrist: eine Woche nach dem Startbeleg (§ 6 Abs. 3). */
export function registrationDeadline(startCreatedAt: string): string | null {
  const start = Date.parse(startCreatedAt)
  if (Number.isNaN(start)) return null
  return new Date(start + 7 * 86_400_000).toISOString()
}

/** true, wenn seit dem letzten DEP-Export mehr als ein Quartal vergangen ist oder nie exportiert wurde. */
export function depBackupOverdue(lastExportAt: string | null, now: Date = new Date()): boolean {
  if (!lastExportAt) return true
  const at = Date.parse(lastExportAt)
  return Number.isNaN(at) || now.getTime() - at > DEP_BACKUP_DAYS * 86_400_000
}

/** „2026-11“ → „November 2026“. */
export function formatMonth(value: string): string {
  const match = /^(\d{4})-(\d{2})$/.exec(value)
  if (!match) return value
  const date = new Date(Date.UTC(Number(match[1]), Number(match[2]) - 1, 1))
  return new Intl.DateTimeFormat('de-AT', { month: 'long', year: 'numeric', timeZone: 'UTC' }).format(date)
}

/** Prüfdatum: gültiges Datum, nicht in der Zukunft und nicht vor dem geprüften Beleg. */
export function checkDateError(value: string, notBefore: string | null, today: string): string | null {
  if (!isIsoDate(value)) return 'Bitte ein gültiges Datum wählen.'
  if (value > today) return 'Das Datum darf nicht in der Zukunft liegen.'
  if (notBefore && value < notBefore) return `Nicht vor dem ${formatIsoDate(notBefore)}.`
  return null
}

export { formatIsoDate, formatViennaDateTime }
