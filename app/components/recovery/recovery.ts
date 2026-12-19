import type { BackupSummary, RecoveryAction, RecoveryErrorCode, RecoveryProblem } from './types'

/** Mindestlänge für das Passwort einer externen Sicherung. */
export const MIN_BACKUP_PASSWORD_LENGTH = 10
export const MAX_BACKUP_PATH_LENGTH = 1024

const CODES: RecoveryErrorCode[] = ['wrong_password', 'corrupt', 'missing_medium', 'no_space', 'access_denied', 'continuity']

/** Prüft einen Pfad auf sichtbaren Inhalt ohne Steuerzeichen. Liefert den getrimmten Pfad oder null. */
export function cleanPath(value: string): string | null {
  const path = value.trim()
  if (!path || path.length > MAX_BACKUP_PATH_LENGTH) return null
  return Array.from(path).some(c => /\p{Cc}/u.test(c)) ? null : path
}

export function passwordProblem(password: string, confirmation: string): string {
  if (Array.from(password).length < MIN_BACKUP_PASSWORD_LENGTH) {
    return `Passwort braucht mindestens ${MIN_BACKUP_PASSWORD_LENGTH} Zeichen.`
  }
  if (password !== confirmation) return 'Passwörter stimmen nicht überein.'
  return ''
}

/** Nur vollständige, plausible Zusammenfassungen werden angezeigt oder bestätigt. */
export function isBackupSummary(value: unknown): value is BackupSummary {
  if (!value || typeof value !== 'object') return false
  const s = value as Record<string, unknown>
  const count = (n: unknown) => typeof n === 'number' && Number.isSafeInteger(n) && n >= 0
  const text = (t: unknown) => t === null || (typeof t === 'string' && t.length <= 200)
  return typeof s.createdAt === 'string' && !Number.isNaN(Date.parse(s.createdAt))
    && typeof s.generation === 'number' && Number.isSafeInteger(s.generation) && s.generation >= 0
    && text(s.registerId) && text(s.lastFiscalReceipt) && count(s.salesCount) && count(s.parkedCount)
}

export function sameBackup(a: BackupSummary, b: BackupSummary): boolean {
  return a.createdAt === b.createdAt && a.generation === b.generation && a.registerId === b.registerId
    && a.lastFiscalReceipt === b.lastFiscalReceipt && a.salesCount === b.salesCount && a.parkedCount === b.parkedCount
}

function reasonText(reason: unknown): string {
  if (typeof reason === 'string') return reason
  if (reason instanceof Error) return reason.message
  if (reason && typeof reason === 'object' && typeof (reason as { message?: unknown }).message === 'string') {
    return (reason as { message: string }).message
  }
  return ''
}

/** Ordnet Fehler eindeutigen Ursachen zu: zuerst über einen Code, sonst über den Text. */
export function classify(reason: unknown): RecoveryErrorCode | null {
  const code = reason && typeof reason === 'object' ? (reason as { code?: unknown }).code : undefined
  if (typeof code === 'string' && (CODES as string[]).includes(code)) return code as RecoveryErrorCode
  const text = reasonText(reason).toLowerCase()
  if (/kontinuit|continuity|veraltet|stale|generation/.test(text)) return 'continuity'
  if (/passwort|password|entschlüssel|decrypt|authenti/.test(text)) return 'wrong_password'
  if (/speicherplatz|kein platz|no space|disk full|datenträger voll|os error 28|enospc|quota/.test(text)) return 'no_space'
  if (/zugriff verweigert|keine berechtigung|permission denied|access denied|os error 13|eacces|schreibgeschützt|read-only/.test(text)) return 'access_denied'
  if (/beschädigt|corrupt|prüfsumme|checksum|integrit|unvollständig|truncated|ungültiges format|invalid format|malformed/.test(text)) return 'corrupt'
  if (/nicht gefunden|not found|no such file|os error 2\b|enoent|kein medium|nicht verfügbar|unavailable|not mounted|nicht eingehängt|os error 3\b/.test(text)) return 'missing_medium'
  return null
}

const SUBJECT: Record<RecoveryAction, string> = {
  export: 'Sicherung wurde nicht erstellt.',
  inspect: 'Sicherung konnte nicht geprüft werden.',
  restore: 'Wiederherstellung wurde nicht abgeschlossen.',
}

/** Konkrete deutsche Meldung mit nächsten Schritten. Behauptet nie einen Erfolg. */
export function describeProblem(reason: unknown, action: RecoveryAction): RecoveryProblem {
  const code = classify(reason)
  const title = SUBJECT[action]
  switch (code) {
    case 'wrong_password':
      return {
        title,
        message: 'Das Passwort passt nicht zu dieser Sicherung.',
        steps: ['Passwort genau so eingeben, wie es beim Erstellen vergeben wurde (Groß-/Kleinschreibung beachten).', 'Bei unbekanntem Passwort eine andere geprüfte Sicherung verwenden.'],
      }
    case 'corrupt':
      return {
        title,
        message: 'Die Sicherungsdatei ist beschädigt oder unvollständig.',
        steps: ['Diese Datei nicht verwenden.', 'Die neueste intakte Sicherung suchen und prüfen.', 'Speichermedium auf Fehler prüfen oder ersetzen.'],
      }
    case 'missing_medium':
      return {
        title,
        message: action === 'export'
          ? 'Zielordner oder Speichermedium ist nicht erreichbar.'
          : 'Datei oder Speichermedium ist nicht erreichbar.',
        steps: ['USB-Stick oder Laufwerk anschließen und warten, bis es erkannt wird.', 'Pfad und Dateinamen prüfen.', 'Danach erneut versuchen.'],
      }
    case 'no_space':
      return {
        title,
        message: action === 'restore'
          ? 'Auf der Kasse ist zu wenig Speicherplatz frei.'
          : 'Auf dem Ziel ist zu wenig Speicherplatz frei.',
        steps: action === 'restore'
          ? ['Speicherplatz auf dem Kassengerät freigeben.', 'Der bisherige Datenstand bleibt maßgeblich. Danach erneut prüfen.']
          : ['Anderes Speichermedium verwenden oder Platz freigeben.', 'Danach Sicherung erneut erstellen und prüfen.'],
      }
    case 'access_denied':
      return {
        title,
        message: 'Kein Schreib- oder Lesezugriff auf diesen Pfad.',
        steps: ['Schreibschutz des Mediums prüfen.', 'Einen Ordner wählen, auf den die Kasse zugreifen darf.'],
      }
    case 'continuity':
      return {
        title,
        message: 'Die Sicherung passt nicht zum fiskalischen Stand dieser Kasse oder ist veraltet.',
        steps: ['Nicht weiterverkaufen.', 'Neueste Sicherung derselben Kasse suchen und prüfen.', 'Unter Schicht → RKSV den Status kontrollieren.'],
      }
    default: {
      const detail = reasonText(reason).trim().slice(0, 300)
      return {
        title,
        message: detail || 'Unbekannter Fehler im lokalen Speicher.',
        steps: ['Speichermedium und Pfad prüfen.', 'Danach erneut versuchen. Erst nach einer erfolgreichen Prüfung gilt eine Sicherung als verwendbar.'],
      }
    }
  }
}
