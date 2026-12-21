import { csvText, formatViennaDateTime, isIsoDate, shiftDate, viennaDate } from '../operations/operations'

export const labels = { in: 'Kommen', break_start: 'Pause', break_end: 'Pause Ende', out: 'Gehen' }
export type Kind = keyof typeof labels
export type Entry = {
  id: number
  employeeName: string
  kind: Kind
  at: string
  recordedAt: string
  recordedById: string
  note: string
  replacesId: number | null
}
export type TimeStorage = {
  entries(employeeId: string): Promise<Entry[]>
  record(request: {
    requestId: string, employeeId: string, recordedById: string, kind: Kind,
    at?: string, note?: string, replacesId?: number
  }): Promise<void>
}

export function status(entries: Entry[]) {
  const last = entries.at(-1)?.kind
  if (!last || last === 'out') return { text: 'Abwesend', actions: ['in'] as Kind[], present: false }
  if (last === 'break_start') return { text: 'In Pause', actions: ['break_end'] as Kind[], present: true }
  return { text: 'Anwesend', actions: ['break_start', 'out'] as Kind[], present: true }
}

const wall = new Intl.DateTimeFormat('de-AT', { timeZone: 'Europe/Vienna', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' })
export function localTimes(date: string, time: string) {
  if (!isIsoDate(date) || !/^\d\d:\d\d$/.test(time)) return []
  return ['+02:00', '+01:00'].map(offset => new Date(date + 'T' + time + offset))
    .filter(d => Number.isFinite(+d) && viennaDate(d) === date && wall.format(d) === time)
}

export function summary(entries: Entry[], from: string, to: string, now: number) {
  if (!isIsoDate(from) || !isIsoDate(to) || to < from) return null
  const start = localTimes(from, '00:00')[0]?.getTime()
  const end = localTimes(shiftDate(to, 1), '00:00')[0]?.getTime()
  if (!start || !end) return null
  let work = 0
  let pause = 0
  const rows = entries.filter((entry, i) => {
    const at = Date.parse(entry.at)
    const next = entries[i + 1]
    const ms = Math.max(0, Math.min(end, next ? Date.parse(next.at) : now) - Math.max(start, at))
    if (entry.kind === 'break_start') pause += ms
    else if (entry.kind !== 'out') work += ms
    return at >= start && at < end
  })
  return { rows, work, pause, from, to }
}

export function hours(ms: number) {
  const minutes = Math.floor(ms / 60000)
  return Math.floor(minutes / 60) + ':' + String(minutes % 60).padStart(2, '0')
}

export function timeCsv(name: string, report: NonNullable<ReturnType<typeof summary>>) {
  return '\uFEFF' + [
    ['Mitarbeiter', name, report.from, report.to],
    ['Arbeitszeit', hours(report.work), 'Pause', hours(report.pause)],
    ['Zeit (Wien)', 'UTC', 'Buchung', 'Name', 'Grund', 'Ersetzt Nr.'],
    ...report.rows.map(e => [formatViennaDateTime(e.at), e.at, labels[e.kind], e.employeeName, e.note, String(e.replacesId ?? '')]),
  ].map(row => row.map(csvText).join(';')).join('\r\n') + '\r\n'
}
