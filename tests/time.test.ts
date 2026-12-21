import { expect, it } from 'vitest'
import { localTimes, summary, timeCsv, type Entry, type Kind } from '../app/components/staff/time'

const event = (kind: Kind, at: string): Entry => ({
  kind, at, employeeName: 'Monika', id: 1, recordedAt: at, recordedById: 'm', replacesId: null, note: '',
})

it('zählt am kurzen und langen Wiener Tag nur die tatsächlich verstrichene Zeit', () => {
  const entries = [event('in', '2026-03-27T18:00:00Z'), event('out', '2026-11-01T04:00:00Z')]
  expect(localTimes('2026-03-29', '02:30')).toHaveLength(0)
  expect(localTimes('2026-10-25', '02:30')).toHaveLength(2)
  for (const [date, hours] of [['2026-03-29', 23], ['2026-10-25', 25]] as const) {
    expect(summary(entries, date, date, Date.now())?.work).toBe(hours * 3600000)
  }
})

it('grenzt eine laufende Schicht samt Pause am Monatsbeginn ab', () => {
  const day = '2026-02-01'
  const entries = [event('in', '2026-01-31T20:00:00Z'), event('break_start', '2026-01-31T22:30:00Z'),
    event('break_end', '2026-01-31T23:15:00Z')]
  const report = summary(entries, day, day, Date.parse('2026-02-01T00:15:00Z'))!
  expect(report.pause).toBe(900000)
  expect(report.work).toBe(3600000)
  expect(timeCsv('Monika', report)).toContain('Pause Ende')
})
