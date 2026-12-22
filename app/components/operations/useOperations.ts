import { ref, shallowRef } from 'vue'
import { inMemoryJournal, type MovementRequest } from './movementJournal'
import { createRequestId } from '../../domain/register'
import { dailyReportCsv, isIsoDate, reportChecks, reportFilename, viennaDate } from './operations'
import type { CashCounts, CashMovementKind, DailyReport, OperationsStorage, ReportPeriod, Shift } from './types'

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
  employee: () => string | undefined = () => undefined,
) {
  const shift = ref<Shift | null>(null)
  const shiftLoaded = ref(false)
  const shiftError = ref('')
  const historyError = ref('')
  const movementJournal = storage.movementJournal ?? inMemoryJournal(storage)
  const recovery = ref<{ request: MovementRequest, booked: boolean } | null>(null)

  function booked(current: Shift | null, request: MovementRequest) {
    if (!current || current.shiftId !== request.shiftId) throw new Error('Die Schicht stimmt nicht mit der Vormerkung überein.')
    const movement = current.movements.find(m => m.requestId === request.requestId)
    if (!movement) return false
    if ((movement.employeeId ?? null) !== (request.employeeId ?? null) || movement.kind !== request.kind || movement.amountCents !== request.amountCents
      || movement.reason !== request.reason || movement.shiftId !== request.shiftId) {
      throw new Error('Die Kassenbewegung weicht von der Vormerkung ab. Bitte prüfen.')
    }
    return true
  }
  const lastClosed = ref<Shift | null>(null)
  const history = ref<Shift[]>([])
  const historyLoaded = ref(false)
  const report = shallowRef<DailyReport | null>(null)
  const reportDate = ref(viennaDate())
  const reportLoading = ref(false)
  const reportError = ref('')
  const busy = ref(false)
  const error = ref('')
  const notice = ref<{ text: string, tone: 'success' | 'info' }>()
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
      const pending = await movementJournal.read()
      const current = await storage.getShift()
      recovery.value = pending ? { request: pending, booked: booked(current, pending) } : null
      shift.value = current
      shiftLoaded.value = true
      shiftError.value = ''
      return true
    } catch (cause) {
      shiftLoaded.value = false
      shiftError.value = errorText(cause, 'Schicht konnte nicht geladen werden.')
      return false
    }
  }

  async function loadHistory(): Promise<boolean> {
    try {
      history.value = await storage.listShifts()
      historyLoaded.value = true
      historyError.value = ''
      return true
    } catch (cause) {
      historyLoaded.value = false
      historyError.value = errorText(cause, 'Frühere Abschlüsse konnten nicht geladen werden.')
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
    if (busy.value || recovery.value || shiftError.value) return null
    busy.value = true
    error.value = ''
    notice.value = undefined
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

  function actorArgs(id?: string, counts?: CashCounts): [string?, CashCounts?] {
    if (counts) return [id, counts]
    return id ? [id] : []
  }

  async function openShift(openingCents: number, counts?: CashCounts): Promise<boolean> {
    const result = await book(
      'open',
      JSON.stringify([openingCents, counts, employee()]),
      id => storage.openShift(id, openingCents, ...actorArgs(employee(), counts)),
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
    notice.value = { tone: 'success', text: 'Schicht eröffnet.' }
    return true
  }

  async function cashMovement(kind: CashMovementKind, amountCents: number, reason: string, employeeId = employee()): Promise<boolean> {
    const current = shift.value
    if (busy.value || !current || current.status !== 'open' || recovery.value || shiftError.value) return false
    const key = JSON.stringify([current.shiftId, kind, amountCents, reason])
    const requestId = requestIdFor('movement', key)
    const request = { requestId, shiftId: current.shiftId, kind, amountCents, reason, ...(employeeId && { employeeId }) }
    busy.value = true
    error.value = ''
    notice.value = undefined
    try {
      let result: Shift
      try {
        await movementJournal.prepare(request)
        result = await storage.cashMovement(requestId, current.shiftId, kind, amountCents, reason, ...(employeeId ? [employeeId] as const : []))
        if (!booked(result, request)) throw new Error('Bestätigung fehlt.')
      } catch (cause) {
        const fresh = await storage.getShift()
        if (!fresh || !booked(fresh, request)) {
          // Die Freigabe prüft in SQLite nochmals, ob inzwischen gebucht wurde.
          await movementJournal.acknowledge(requestId, false)
          shift.value = fresh
          error.value = errorText(cause, 'Kassenbewegung konnte nicht gebucht werden.')
          return false
        }
        result = fresh
      }
      await movementJournal.acknowledge(requestId, true)
      attempt.value = null
      shift.value = result
      onChanged()
      notice.value = { tone: 'success', text: kind === 'deposit' ? 'Einlage gebucht.' : 'Entnahme gebucht.' }
      return true
    } catch (cause) {
      shiftLoaded.value = false
      shiftError.value = 'Kassenbewegung ungeklärt. Bitte nicht erneut buchen. ' + errorText(cause, 'Speicher prüfen.')
      return false
    } finally {
      busy.value = false
    }
  }

  async function resolveMovement(retry: boolean) {
    if (busy.value || !recovery.value || !shiftLoaded.value) return
    const { request, booked: saved } = recovery.value
    if (retry && !saved) {
      recovery.value = null
      attempt.value = { action: 'movement', id: request.requestId, key: '', uncertain: true }
      await cashMovement(request.kind, request.amountCents, request.reason, request.employeeId ?? undefined)
      return
    }
    busy.value = true
    try {
      await movementJournal.acknowledge(request.requestId, saved)
      recovery.value = null
      attempt.value = null
      notice.value = { tone: 'success', text: saved ? 'Buchung abgeglichen.' : 'Vormerkung verworfen.' }
    } catch (cause) {
      shiftLoaded.value = false
      shiftError.value = errorText(cause, 'Abgleich fehlgeschlagen.')
    } finally {
      busy.value = false
    }
  }

  async function closeShift(countedCents: number, counts?: CashCounts, foreignCounts?: Record<string, number>): Promise<boolean> {
    const current = shift.value
    if (!current || current.status !== 'open') return false
    const result = await book(
      'close',
      JSON.stringify([current.shiftId, countedCents, counts, foreignCounts, employee()]),
      id => foreignCounts
        ? storage.closeShift(id, current.shiftId, countedCents, employee(), counts, foreignCounts)
        : storage.closeShift(id, current.shiftId, countedCents, ...actorArgs(employee(), counts)),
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
    void loadHistory()
    return true
  }

  let reportToken = 0
  let reportPeriod: ReportPeriod | undefined
  function reloadReport() {
    return loadReport(reportDate.value, reportPeriod)
  }
  async function loadReport(date: string, period?: ReportPeriod): Promise<boolean> {
    if (!isIsoDate(date) || date > viennaDate()) {
      reportError.value = 'Bitte ein gültiges Datum wählen.'
      return false
    }
    reportDate.value = date
    reportPeriod = period
    const token = ++reportToken
    reportLoading.value = true
    report.value = null
    notice.value = undefined
    reportError.value = ''
    try {
      const loaded = period && storage.periodReport ? await storage.periodReport(period) : await storage.dailyReport(date)
      if (period && loaded.endDate !== period.to) throw new Error('Das Enddatum stimmt nicht mit der Auswahl überein.')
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
    notice.value = undefined
    try {
      const saved = await storage.exportCsv(reportFilename(current.date, current.endDate), dailyReportCsv(current))
      notice.value = saved
        ? { tone: 'success', text: `CSV gespeichert: ${saved}` }
        : { tone: 'info', text: 'Export abgebrochen.' }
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
    shiftError,
    historyError,
    recovery,
    resolveMovement,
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
    periods: !!storage.periodReport,
    loadReport,
    reloadReport,
    exportReport,
  }
}

export type Operations = ReturnType<typeof useOperations>
