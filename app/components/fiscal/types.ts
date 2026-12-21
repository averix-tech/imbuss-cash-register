/**
 * Schnittstelle zwischen der RKSV-Oberfläche und dem Kassen-Backend (Tauri).
 *
 * Die Oberfläche hält keinen fiskalischen Zustand selbst: Jeder angezeigte
 * Betriebszustand stammt aus `FiscalStorage.status()`. Schlüssel, PINs und
 * Signaturen bleiben im Backend; die Oberfläche sieht nur Prüfwerte und
 * Zertifikatsdaten und speichert nichts im Browser (kein localStorage).
 */

/** Vom Backend bestätigter Betriebszustand der Registrierkasse. */
export type FiscalMode = 'setup' | 'production' | 'closed'

/** Zustand der zuletzt durchgeführten Prüfung der Signaturerstellungseinheit. */
export type SignerState = 'unchecked' | 'ok' | 'failed'

/** Belegarten, die die Oberfläche selbst auslösen kann (alle mit Betrag 0 oder Training). */
export type SpecialReceiptKind = 'zero' | 'training' | 'monthly' | 'annual'

/** Klassifizierung eines fiskalischen Belegs im DEP. */
export type FiscalReceiptKind =
  | 'start'
  | 'normal'
  | 'cancellation'
  | 'training'
  | 'zero'
  | 'monthly'
  | 'annual'
  | 'collective'
  | 'closing'

/** Betriebsdaten für den Belegkopf und die FinanzOnline-Registrierung. */
export type FiscalBusiness = {
  name: string
  address: string
  /** Steuernummer (z. B. 12-345/6789) oder UID (ATU12345678). */
  taxNumber: string
}

/** Unterstützte Signaturerstellungseinheit, wie sie das Backend anbietet. */
export type SignerOption = {
  id: string
  label: string
  /** true, wenn die Einheit ohne Internet signiert (z. B. Signaturkarte im Kartenleser). */
  offline: boolean
  hint?: string
}

/** Ergebnis der Prüfung der Signaturerstellungseinheit durch das Backend. */
export type SignerInfo = {
  optionId: string
  state: SignerState
  /** Seriennummer des Zertifikats (hexadezimal), für FinanzOnline nötig. */
  certificateSerial: string | null
  issuer: string | null
  /** ISO-Zeitpunkt. */
  validUntil: string | null
  /** ISO-Zeitpunkt der letzten Prüfung. */
  checkedAt: string | null
  /** Fehlerbeschreibung bei state = 'failed'. */
  message: string | null
}

/** Ein vom Backend erzeugter und im DEP gespeicherter Beleg. */
export type FiscalReceipt = {
  period?: string | null
  replaces?: string | null
  /** Belegnummer innerhalb der Kasse. */
  receiptNumber: string
  kind: FiscalReceiptKind
  /** ISO-Zeitpunkt. */
  createdAt: string
  totalCents: number
  /** Maschinenlesbarer Code (Inhalt des QR-Codes) gemäß Detailspezifikation. */
  qrPayload: string
  /** true, wenn der Beleg mit „Sicherheitseinrichtung ausgefallen“ erstellt wurde. */
  signatureFailed: boolean
}

/** Protokolliertes Ergebnis der Prüfung mit der BMF-Belegcheck-App. */
export type VerificationRecord = {
  receipt: 'start' | 'annual'
  receiptNumber: string
  /** YYYY-MM-DD. */
  checkedOn: string
  result: 'ok' | 'failed'
  checkedBy: string
  note: string
  /** ISO-Zeitpunkt der Speicherung. */
  recordedAt: string
}

/** Laufender Ausfall der Signaturerstellungseinheit (RKSV § 17). */
export type FiscalOutage = {
  /** ISO-Zeitpunkt des Ausfallbeginns. */
  since: string
  reason: string
  /** Anzahl der Belege mit „Sicherheitseinrichtung ausgefallen“ seit Beginn. */
  unsignedReceipts: number
  /** true, wenn das Backend den Ausfall selbst erkannt hat (statt manueller Meldung). */
  detected: boolean
}

/**
 * Einrichtungsstand der Karten-PIN. Die PIN selbst verlässt das Backend nie;
 * die Oberfläche sieht nur den Einrichtungsstatus.
 */
export type CardPinStatus = {
  /** true, wenn eine formal gültige PIN zur Verfügung steht. */
  configured: boolean
  /** true, wenn kein sicherer Speicher des Betriebssystems verfügbar ist und die PIN nur bis zum Neustart gilt. */
  sessionOnly: boolean
}

/** Vollständiger RKSV-Status, wie ihn das Backend bestätigt. */
export type FiscalStatus = {
  mode: FiscalMode
  business: FiscalBusiness | null
  /** Kassenidentifikationsnummer. */
  registerId: string | null
  signerOptions: SignerOption[]
  signer: SignerInfo | null
  /** Einrichtungsstand der Karten-PIN (nie die PIN selbst). */
  cardPin: CardPinStatus
  /** Prüfwert des AES-256-Schlüssels; der Schlüssel selbst bleibt im Backend. */
  aesChecksum: string | null
  startReceipt: FiscalReceipt | null
  registration: { registeredOn: string, reference: string, recordedAt: string } | null
  startVerification: VerificationRecord | null
  outage: FiscalOutage | null
  /** Fällige Sonderbelege: Monat als YYYY-MM, Jahr als YYYY. */
  due: { monthly: string | null, annual: string | null }
  /** Jahresbeleg, dessen Prüfung mit der Belegcheck-App noch protokolliert werden muss. */
  annualVerification?: VerificationRecord | null
  annualVerifications?: VerificationRecord[]
  annualVerificationPending: FiscalReceipt | null
  lastReceipt: FiscalReceipt | null
  /** ISO-Zeitpunkt des letzten DEP-Exports oder null. */
  lastDepExportAt: string | null
}

export type FiscalConfigInput =
  | { step: 'business', business: FiscalBusiness, registerId: string }
  | { step: 'signer', signerId: string }
  | { step: 'aes' }

export type RegistrationInput = {
  /** YYYY-MM-DD. */
  registeredOn: string
  /** Bestätigungs- oder Referenznummer aus FinanzOnline, optional. */
  reference: string
}

export type VerificationInput = Omit<VerificationRecord, 'recordedAt'>

/** Ergebnis eines DEP-Exports mit Prüfung durch das Backend. */
export type DepExportResult = {
  path: string
  receiptCount: number
  /** Ergebnis der Struktur- und Signaturkettenprüfung der exportierten Datei. */
  structureValid: boolean
  chainValid: boolean
  issues: string[]
}

/**
 * Adapter zum Backend. requestId ist eine Vorgangs-ID: Wiederholungen mit
 * derselben ID erzeugen keinen zweiten Beleg, sondern liefern den bereits
 * gespeicherten.
 */
export type FiscalStorage = {
  status: () => Promise<FiscalStatus>
  closeRegister?: (requestId: string, confirmRegisterId: string) => Promise<FiscalReceipt>
  replaceAnnual?: (requestId: string, replaces: string) => Promise<FiscalReceipt>
  findSpecial?: (number: string) => Promise<FiscalReceipt>
  /** Speichert einen Einrichtungsschritt; der AES-Schlüssel wird im Backend erzeugt. */
  configure: (input: FiscalConfigInput) => Promise<void>
  /** Prüft Signaturerstellungseinheit und Zertifikat (ohne Online-Dienst des BMF). */
  checkSigner: () => Promise<SignerInfo>
  /**
   * Prüft die Karten-PIN an der Signaturkarte und speichert sie bei Erfolg im
   * sicheren Speicher des Betriebssystems, sonst nur für die laufende Sitzung.
   * Eigener Befehl: Die PIN gelangt nie in das Fiskaljournal.
   */
  saveCardPin: (pin: string) => Promise<CardPinStatus>
  createStartReceipt: (requestId: string) => Promise<FiscalReceipt>
  confirmRegistration: (input: RegistrationInput) => Promise<void>
  /** Protokolliert das in der BMF-Belegcheck-App abgelesene Prüfergebnis. */
  recordStartVerification: (input: VerificationInput) => Promise<void>
  createSpecialReceipt: (requestId: string, kind: SpecialReceiptKind) => Promise<FiscalReceipt>
  /** Speichert das DEP; null bei Abbruch der Dateiauswahl. */
  exportDep: () => Promise<DepExportResult | null>
  /** Erfasst einen Ausfall der Signaturerstellungseinheit. */
  beginOutage: (requestId: string, reason: string) => Promise<void>
  /** Prüft die Einheit erneut und erstellt bei Erfolg den signierten Sammelbeleg. */
  recoverSigner: (requestId: string) => Promise<FiscalReceipt>
  /**
   * Optional: liefert den AES-Schlüssel (Base64) zur einmaligen Eingabe in
   * FinanzOnline. Die Oberfläche zeigt ihn nur kurz an und speichert ihn nicht.
   */
  revealAesKey?: () => Promise<string>
}
