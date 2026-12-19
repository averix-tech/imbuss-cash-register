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

export type RecoveryErrorCode = 'wrong_password' | 'corrupt' | 'missing_medium' | 'no_space' | 'access_denied' | 'continuity'

export type RecoveryAction = 'export' | 'inspect' | 'restore'

export type RecoveryProblem = {
  title: string
  message: string
  steps: string[]
}
