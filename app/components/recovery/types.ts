/** Kennzahlen einer geschützten Sicherung, wie sie das Backend nach Export, Prüfung oder Wiederherstellung meldet. */
export type BackupSummary = {
  /** Zeitpunkt der Sicherung (ISO 8601). */
  createdAt: string
  /** Fortlaufende Generation des Datenstands; dient der Kontinuitätsprüfung. */
  generation: number
  /** Kassenidentifikationsnummer; null vor der RKSV-Inbetriebnahme. */
  registerId: string | null
  /** Letzte fiskalische Belegnummer im gesicherten Stand. */
  lastFiscalReceipt: string | null
  salesCount: number
  parkedCount: number
}

/**
 * Schnittstelle zum lokalen Speicher. Passwörter werden nur durchgereicht,
 * nie gespeichert. Fehler kommen als Text (Tauri) oder Error; optional mit
 * einem Code aus RecoveryErrorCode für eine eindeutige Zuordnung.
 */
export type RecoveryStorage = {
  exportProtected: (destination: string, password: string) => Promise<BackupSummary>
  inspectProtected: (source: string, password: string) => Promise<BackupSummary>
  restoreProtected: (source: string, password: string, expected: BackupSummary) => Promise<BackupSummary>
}

export type RecoveryErrorCode =
  | 'wrong_password' | 'corrupt' | 'not_backup' | 'too_large' | 'newer'
  | 'missing_medium' | 'read_failed' | 'write_failed' | 'no_space' | 'access_denied' | 'exists' | 'path'
  | 'not_empty' | 'changed' | 'install_incomplete' | 'local_unavailable'
  | 'stale' | 'foreign' | 'diverged' | 'evidence_unknown' | 'hold' | 'continuity'

export type RecoveryAction = 'export' | 'inspect' | 'restore'

export type RecoveryProblem = {
  code: RecoveryErrorCode | null
  title: string
  message: string
  steps: string[]
  /** Dieselbe Datei kann nach Behebung der Ursache unverändert erneut geprüft werden. */
  retrySameFile?: boolean
}

/**
 * Offene Bestellung, die eine externe Sicherung nicht enthält: noch nicht
 * geparkt oder eine geparkte Bestellung mit ungespeicherten Änderungen.
 */
export type OpenDraft =
  | { state: 'unparked', name: null, itemCount: number, totalCents: number }
  /** Ohne speicherbaren Zwischenstand gibt es keinen Zahlbetrag. */
  | { state: 'unsaved', name: string, itemCount: number, totalCents: number | null }

/** Geprüfter Altbestand. Die Freigabe übermittelt die unveränderte Vorschau. */
export type LegacyReview = {
  reason: 'noParkedReference' | 'noPriorSale'
  request: Omit<import('../../domain/register').SaleRequest, 'parkedOrderId'> & { parkedOrderId: null }
  totalCents: number
  cardPayment: boolean
  saleCount: number
  lastSale: { saleId: number, requestId: string, createdAt: string, totalCents: number } | null
  parkedOrders: number
  digest: string
}
