import { ref, shallowRef } from 'vue'
import { createRequestId } from '../../domain/register'
import { dailyReportCsv, isIsoDate, reportChecks, reportFilename, viennaDate } from './operations'
import type { CashMovementKind, DailyReport, OperationsStorage, Shift } from './types'

type ActionKind = 'open' | 'movement' | 'close'

/**
 * Offene Buchungsanfrage. Bei einem Fehler bleibt sie erhalten, damit eine
 * Wiederholung dieselbe Buchungs-ID verwendet. Ist unklar, ob die Buchung
 * gespeichert wurde (uncertain), wird die ID auch bei geänderten Eingaben
 * weiterverwendet; der Speicher lehnt dann abweichende Daten ab, statt doppelt
 * zu buchen.
 */
type Attempt = { action: ActionKind, key: string, id: string, uncertain: boolean }

export function errorText(error: unknown, fallback: string): string {
  if (typeof error === 'string' && error.trim()) return error
  if (error instanceof Error && error.message.trim()) return error.message
  return fallback
}

export function useOperations(
  storage: OperationsStorage,
  onChanged: () => void,
  generateId: () => string = createRequestId,
) {
  const shift = ref<Shift | null>(null)
  const shiftLoaded = ref(false)
  const lastClosed = ref<Shift | null>(null)
  const history = ref<Shift[]>([])
  const historyLoaded = ref(false)
  const report = shallowRef<DailyReport | null>(null)
  const reportDate = ref(viennaDate())
  const reportLoading = ref(false)
  const reportError = ref('')
  const busy = ref(false)
  const error = ref('')
  const notice = ref('')
  const attempt = ref<Attempt | null>(null)

  function requestIdFor(action: ActionKind, key: string): string {
    const current = attempt.value
    if (current && current.action === action && (current.key === key || current.uncertain)) {
      return current.id
    }
    const id = generateId()
    attempt.value = { action, key, id, uncertain: false }
    return id
  }

  async function loadShift(): Promise<boolean> {
    try {
      shift.value = await storage.getShift()
      shiftLoaded.value = true
      return true
    } catch (cause) {
      error.value = errorText(cause, 'Schicht konnte nicht geladen werden.')
      return false
    }
  }

  async function loadHistory(): Promise<boolean> {
    try {
      history.value = await storage.listShifts()
      historyLoaded.value = true
      return true
    } catch (cause) {
      error.value = errorText(cause, 'Frühere Abschlüsse konnten nicht geladen werden.')
      return false
    }
  }

  async function init(): Promise<void> {
    busy.value = true
    error.value = ''
    try {
      await loadShift()
      await loadHistory()
    } finally {
      busy.value = false
    }
  }

  /**
   * Führt eine Buchung aus. Schlägt sie fehl, wird der Speicherstand neu
   * gelesen: Ist die Buchung dort bereits sichtbar, gilt sie als erfolgreich.
   */
  async function book(
    action: ActionKind,
    key: string,
    send: (requestId: string) => Promise<Shift>,
    landed: (requestId: string) => Promise<Shift | null>,
    fallback: string,
  ): Promise<Shift | null> {
    if (busy.value) return null
    busy.value = true
    error.value = ''
    notice.value = ''
    const requestId = requestIdFor(action, key)
    try {
      const result = await send(requestId)
      attempt.value = null
      onChanged()
      return result
    } catch (cause) {
      const message = errorText(cause, fallback)
      try {
        const stored = await landed(requestId)
        if (stored) {
          attempt.value = null
          onChanged()
          return stored
        }
        if (attempt.value) attempt.value.uncertain = false
      } catch {
        if (attempt.value) attempt.value.uncertain = true
      }
      error.value = message
      return null
    } finally {
      busy.value = false
    }
  }

  async function openShift(openingCents: number): Promise<boolean> {
    const result = await book(
      'open',
      String(openingCents),
      id => storage.openShift(id, openingCents),
      async (id) => {
        const current = await storage.getShift()
        shift.value = current
        return current?.openRequestId === id && current.openingCents === openingCents ? current : null
      },
      'Schicht konnte nicht eröffnet werden.',
    )
    if (!result) return false
    shift.value = result
    lastClosed.value = null
    notice.value = 'Schicht eröffnet.'
    return true
  }

  async function cashMovement(kind: CashMovementKind, amountCents: number, reason: string): Promise<boolean> {
    const current = shift.value
    if (!current || current.status !== 'open') return false
    const result = await book(
      'movement',
      JSON.stringify([current.shiftId, kind, amountCents, reason]),
      id => storage.cashMovement(id, current.shiftId, kind, amountCents, reason),
      async (id) => {
        const fresh = await storage.getShift()
        shift.value = fresh
        const match = fresh?.movements.find(movement => movement.requestId === id)
        return fresh?.shiftId === current.shiftId && match?.kind === kind
          && match.amountCents === amountCents && match.reason === reason ? fresh : null
      },
      'Kassenbewegung konnte nicht gebucht werden.',
    )
    if (!result) return false
    shift.value = result
    notice.value = `${kind === 'deposit' ? 'Einlage' : 'Entnahme'} gebucht.`
    return true
  }

  async function closeShift(countedCents: number): Promise<boolean> {
    const current = shift.value
    if (!current || current.status !== 'open') return false
    const result = await book(
      'close',
      JSON.stringify([current.shiftId, countedCents]),
      id => storage.closeShift(id, current.shiftId, countedCents),
      async (id) => {
        const fresh = await storage.getShift()
        if (fresh?.shiftId === current.shiftId) {
          shift.value = fresh
          return null
        }
        const closed = (await storage.listShifts()).find(entry => entry.shiftId === current.shiftId)
        shift.value = fresh
        return closed?.status === 'closed' && closed.closeRequestId === id && closed.countedCents === countedCents ? closed : null
      },
      'Schicht konnte nicht abgeschlossen werden.',
    )
    if (!result) return false
    shift.value = null
    lastClosed.value = result
    history.value = [result, ...history.value.filter(entry => entry.shiftId !== result.shiftId)]
    notice.value = 'Schicht abgeschlossen.'
    void loadHistory()
    return true
  }

  let reportToken = 0
  async function loadReport(date: string = reportDate.value): Promise<boolean> {
    if (!isIsoDate(date) || date > viennaDate()) {
      reportError.value = 'Bitte ein gültiges Datum wählen.'
      return false
    }
    reportDate.value = date
    const token = ++reportToken
    reportLoading.value = true
    report.value = null
    notice.value = reportError.value = ''
    try {
      const loaded = await storage.dailyReport(date)
      if (token !== reportToken) return false
      if (loaded.date !== date) throw new Error('Das Berichtsdatum stimmt nicht mit der Auswahl überein.')
      report.value = loaded
      return true
    } catch (cause) {
      if (token !== reportToken) return false
      report.value = null
      reportError.value = errorText(cause, 'Tagesbericht konnte nicht geladen werden.')
      return false
    } finally {
      if (token === reportToken) reportLoading.value = false
    }
  }

  async function exportReport(): Promise<boolean> {
    const current = report.value
    if (!current || busy.value || reportLoading.value || current.date !== reportDate.value) return false
    if (reportChecks(current).some(check => !check.ok)) {
      reportError.value = 'Export gesperrt. Bitte Abweichungen im Journal prüfen.'
      return false
    }
    busy.value = true
    reportError.value = ''
    notice.value = ''
    try {
      const saved = await storage.exportCsv(reportFilename(current.date), dailyReportCsv(current))
      notice.value = saved ? `CSV gespeichert: ${saved}` : 'Export abgebrochen.'
      return saved !== null
    } catch (cause) {
      reportError.value = errorText(cause, 'CSV-Export fehlgeschlagen.')
      return false
    } finally {
      busy.value = false
    }
  }

  return {
    shift,
    shiftLoaded,
    lastClosed,
    history,
    historyLoaded,
    report,
    reportDate,
    reportLoading,
    reportError,
    busy,
    error,
    notice,
    init,
    loadShift,
    loadHistory,
    openShift,
    cashMovement,
    closeShift,
    loadReport,
    exportReport,
  }
}

export type Operations = ReturnType<typeof useOperations>
