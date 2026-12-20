import type { BackupSummary, RecoveryAction, RecoveryErrorCode, RecoveryProblem } from './types'

/** Mindestlänge für das Passwort einer externen Sicherung. */
export const MIN_BACKUP_PASSWORD_LENGTH = 10
export const MAX_BACKUP_PATH_LENGTH = 1024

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

/**
 * Wortgleiche Anfänge der deutschen Backend-Meldungen
 * (src-tauri/src/backup/protected.rs, checkout/control.rs, recovery.rs,
 * checkout.rs). Sie gehen den allgemeinen Mustern vor, damit z. B. die
 * Meldung über einen unvollständigen Kassenbestand nicht als beschädigte
 * Sicherungsdatei gilt.
 */
const BACKEND: [string, RecoveryErrorCode][] = [
  ['Das Passwort ist falsch.', 'wrong_password'],
  ['Die Sicherungsdatei ist beschädigt oder unvollständig.', 'corrupt'],
  ['Die Sicherung ist unvollständig oder beschädigt.', 'corrupt'],
  ['Die Datei ist keine Imbuss-Sicherungsdatei.', 'not_backup'],
  ['Die Sicherungsdatei überschreitet 2 GiB.', 'too_large'],
  ['Die Sicherungsdatei stammt aus einer neueren Programmversion.', 'newer'],
  ['Der Datenträger ist voll.', 'no_space'],
  ['Der Speicher ist voll: Der Kontrollstand', 'no_space'],
  ['Das Zielmedium ist nicht verfügbar.', 'missing_medium'],
  ['Die Sicherungsdatei wurde nicht gefunden.', 'missing_medium'],
  ['Die Sicherungsdatei konnte nicht gelesen werden.', 'read_failed'],
  ['Schreibfehler am Ziel.', 'write_failed'],
  ['Auf das Ziel kann nicht geschrieben werden', 'access_denied'],
  ['Am Ziel gibt es bereits eine Datei mit diesem Namen.', 'exists'],
  ['Das Zielverzeichnis existiert bereits.', 'exists'],
  ['Vollständigen Zielpfad mit Laufwerk', 'path'],
  ['Diese Kasse enthält bereits Daten.', 'not_empty'],
  ['Die Datei hat sich seit der Prüfung geändert.', 'changed'],
  ['Der wiederhergestellte Bestand fehlt oder ist unvollständig.', 'install_incomplete'],
  ['Übernahme unterbrochen.', 'install_incomplete'],
  ['Der lokale Speicher ist nicht verfügbar.', 'local_unavailable'],
  ['Die Kassendaten sind älter als der zuletzt bestätigte Kassenstand', 'stale'],
  ['Die Kassendaten gehören zu einer anderen Kasse', 'foreign'],
  ['Die Kassendaten weichen vom bestätigten Kassenstand ab', 'diverged'],
  ['Der erfasste Beleg ist in diesem Kassenstand nicht enthalten.', 'evidence_unknown'],
  ['Der erfasste Beleg ist in diesem Kassenstand enthalten, aber nicht der letzte.', 'hold'],
  ['Der Kontrollstand fehlt oder ist unlesbar.', 'hold'],
  ['Übertragener Kassenstand.', 'hold'],
  ['Dieser Kassenstand enthält RKSV-Belege.', 'hold'],
  ['Dieser Kassenstand enthält keine RKSV-Belege.', 'hold'],
]

const CODES = new Set<string>([...BACKEND.map(([, code]) => code), 'continuity'])

/** Ordnet Fehler eindeutigen Ursachen zu: Code, wortgleiche Backend-Meldung, dann allgemeine Muster. */
export function classify(reason: unknown): RecoveryErrorCode | null {
  const code = reason && typeof reason === 'object' ? (reason as { code?: unknown }).code : undefined
  if (typeof code === 'string' && CODES.has(code)) return code as RecoveryErrorCode
  const raw = reasonText(reason)
  const known = BACKEND.find(([prefix]) => raw.includes(prefix))
  if (known) return known[1]
  const text = raw.toLowerCase()
  if (/kontinuit|continuity|veraltet|stale/.test(text)) return 'continuity'
  if (/passwort|password|entschlüssel|decrypt|authenti/.test(text)) return 'wrong_password'
  if (/speicherplatz|kein platz|no space|disk full|datenträger voll|os error 28|enospc|quota/.test(text)) return 'no_space'
  if (/zugriff verweigert|keine berechtigung|permission denied|access denied|os error 13|eacces|schreibgeschützt|read-only/.test(text)) return 'access_denied'
  if (/beschädigt|corrupt|prüfsumme|checksum|integrit|truncated|ungültiges format|invalid format|malformed/.test(text)) return 'corrupt'
  if (/nicht gefunden|not found|no such file|os error 2\b|enoent|kein medium|nicht verfügbar|unavailable|not mounted|nicht eingehängt|os error 3\b/.test(text)) return 'missing_medium'
  return null
}

const SUBJECT: Record<RecoveryAction, string> = {
  export: 'Sicherung wurde nicht erstellt.',
  inspect: 'Sicherung konnte nicht geprüft werden.',
  restore: 'Wiederherstellung wurde nicht abgeschlossen.',
}

const STOP = 'Nicht kassieren, bis der Kassenstand geklärt ist. Es wurde nichts gebucht.'

/** Konkrete deutsche Meldung mit nächsten Schritten. Behauptet nie einen Erfolg. */
export function describeProblem(reason: unknown, action: RecoveryAction): RecoveryProblem {
  const code = classify(reason)
  const title = SUBJECT[action]
  // Wortgleiche Backend-Anweisungen bleiben erhalten, Schritte ergänzen sie nur.
  const backend = reasonText(reason).trim().slice(0, 400)
  const result = (message: string, steps: string[], retrySameFile = false): RecoveryProblem =>
    ({ code, title, message, steps, ...(retrySameFile ? { retrySameFile } : {}) })
  const sameFile = 'Danach dieselbe Datei mit Passwort erneut prüfen. Eine neue Sicherung ist nicht nötig.'
  switch (code) {
    case 'wrong_password':
      return result('Das Passwort passt nicht zu dieser Sicherung.', [
        'Passwort genau so eingeben, wie es beim Erstellen vergeben wurde (Groß-/Kleinschreibung beachten).',
        'Bei unbekanntem Passwort eine andere geprüfte Sicherung verwenden.',
      ])
    case 'corrupt':
      return result('Die Sicherungsdatei ist beschädigt oder unvollständig. Es wurde nichts wiederhergestellt oder verändert.', [
        'Diese Datei nicht verwenden.',
        'Die neueste intakte Sicherung suchen und prüfen.',
        'Speichermedium auf Fehler prüfen oder ersetzen.',
      ])
    case 'not_backup':
      return result(backend, ['Die Sicherungsdatei mit der Endung .imbuss auswählen und erneut prüfen.'])
    case 'too_large':
      return result(backend, ['Datei nicht löschen.', 'Technische Unterstützung anfordern.'])
    case 'newer':
      return result(backend, [
        'Kasse auf die aktuelle Programmversion aktualisieren.',
        'Die Sicherungsdatei bleibt unverändert. ' + sameFile,
      ], true)
    case 'no_space':
      if (action === 'export') {
        return result('Auf dem Ziel ist zu wenig Speicherplatz frei. Es wurde nichts gespeichert.', [
          'Anderes Speichermedium verwenden oder dort Platz freigeben.',
          'Danach Sicherung erneut erstellen und prüfen.',
        ])
      }
      // Prüfung und Übernahme entpacken die Sicherung auf der Kasse selbst.
      return result(action === 'inspect'
        ? 'Auf dieser Kasse ist zu wenig Speicherplatz frei, um die Sicherung probeweise zu öffnen. Die Sicherungsdatei ist nicht betroffen.'
        : 'Auf dieser Kasse ist zu wenig Speicherplatz frei. Es wurde nichts übernommen, der bisherige Stand bleibt unverändert.', [
        'Auf dem Kassengerät Speicherplatz freigeben (z. B. Downloads oder Papierkorb leeren).',
        action === 'inspect' ? sameFile : 'Danach dieselbe Datei erneut prüfen und wiederherstellen.',
      ], true)
    case 'missing_medium':
      return result(action === 'export'
        ? 'Zielordner oder Speichermedium ist nicht erreichbar. Es wurde nichts gespeichert.'
        : 'Datei oder Speichermedium ist nicht erreichbar.', [
        'USB-Stick oder Laufwerk anschließen und warten, bis es erkannt wird.',
        'Pfad und Dateinamen prüfen.',
        'Danach erneut versuchen.',
      ], action !== 'export')
    case 'read_failed':
      return result(backend, ['Medium neu anschließen, nicht während des Lesens entfernen.', 'Danach dieselbe Datei erneut prüfen.'], true)
    case 'write_failed':
      return action === 'export'
        ? result(backend, ['Medium prüfen und nicht während des Schreibens entfernen.', 'Danach Sicherung erneut erstellen und prüfen.'])
        : result('Die Kasse konnte die Sicherung nicht probeweise öffnen (Schreibfehler auf dem Kassengerät). Die Sicherungsdatei ist nicht betroffen.', [
          'Freien Speicherplatz und Schreibrechte der Kasse prüfen.',
          sameFile,
        ], true)
    case 'access_denied':
      if (action !== 'export') {
        return result('Der Zugriff auf die Datei oder die lokale Probekopie ist gesperrt.', [
          'Leserechte für die Sicherungsdatei und Schreibrechte im lokalen Daten- und Temp-Ordner prüfen.',
          sameFile,
        ], true)
      }
      return result('Kein Schreib- oder Lesezugriff auf diesen Pfad.', [
        'Schreibschutz des Mediums prüfen.',
        'Einen Ordner wählen, auf den die Kasse zugreifen darf.',
      ])
    case 'exists':
      return result(backend, ['Einen neuen Dateinamen wählen, z. B. mit Datum und Uhrzeit.'])
    case 'path':
      return result(backend, ['Pfad mit Laufwerk (z. B. E:\\Sicherung\\kasse.imbuss) oder ab / angeben (z. B. /media/USB/kasse.imbuss).'])
    case 'not_empty':
      return result(backend, [
        'Diese Kasse unverändert weiterverwenden. Es wurde nichts ersetzt.',
        'Die Sicherung nur auf einer unbenutzten Ersatzkasse wiederherstellen.',
      ])
    case 'changed':
      return result(backend, ['Dieselbe Datei erneut prüfen.', 'Erst danach wiederherstellen.'], true)
    case 'install_incomplete':
      return result(backend, [
        STOP,
        'Kasse neu starten und Datenordner sowie Laufwerk prüfen.',
        'Keine neue Kasse anlegen. Bei wiederholtem Fehler technische Unterstützung anfordern.',
      ])
    case 'local_unavailable':
      return result(backend, ['Schreibrechte und freien Speicherplatz der Kasse prüfen.', 'Danach erneut versuchen.'], action !== 'export')
    case 'stale':
    case 'diverged':
    case 'evidence_unknown':
      return result(backend, [
        STOP,
        'Diese Sicherung nicht erneut verwenden.',
        'Neueste Sicherung derselben Kasse suchen, prüfen und den letzten Originalbeleg bereithalten.',
      ])
    case 'foreign':
      return result(backend, [
        STOP,
        'Sicherung nur auf einer unbenutzten Ersatzkasse (leeres Kassenverzeichnis) wiederherstellen.',
      ])
    case 'hold':
      return result(backend, [
        'Vor dem Weiterbuchen die Kontinuitätsprüfung abschließen.',
        'Bei RKSV-Betrieb den QR-Code des zuletzt ausgegebenen Originalbelegs bereithalten.',
      ])
    case 'continuity':
      return result('Die Sicherung passt nicht zum fiskalischen Stand dieser Kasse oder ist veraltet.', [
        STOP,
        'Neueste Sicherung derselben Kasse suchen und prüfen.',
        'Unter Schicht → RKSV den Status kontrollieren.',
      ])
    default:
      return result(backend || 'Unbekannter Fehler im lokalen Speicher.', [
        'Speichermedium und Pfad prüfen.',
        'Danach erneut versuchen. Erst nach einer erfolgreichen Prüfung gilt eine Sicherung als verwendbar.',
      ])
  }
}
