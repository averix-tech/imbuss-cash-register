import { fiscal } from '../fiscal/desktop'
import { invoke } from '@tauri-apps/api/core'
import type { DailyReport, OperationsStorage, Shift } from './types'

type StoredShift = Omit<Shift, 'status' | 'totals'> & {
  isOpen: boolean
  tipCents: number
  expectedCents: number
  depositsCents: number
  withdrawalsCents: number
  cashSalesCents: number
  cashRefundsCents: number
}

function shift(row: StoredShift): Shift {
  return {
    ...row,
    status: row.isOpen ? 'open' : 'closed',
    totals: {
      foreignCents: Object.values(row.foreign ?? {}).reduce((sum, h) => sum + h.euroCents, 0),
      tipCents: row.tipCents,
      openingCents: row.openingCents,
      depositCents: row.depositsCents,
      withdrawalCents: row.withdrawalsCents,
      cashSalesCents: row.cashSalesCents,
      cashRefundCents: -row.cashRefundsCents,
      expectedCents: row.expectedCents,
    },
  }
}

type Gross = { count: number, grossCents: number }
type StoredReport = Pick<DailyReport,
  'foreign' | 'drawer' | 'fiscal' | 'cardRefundsConfirmedCents' | 'confirmedCardRefunds' | 'tipCents' | 'journal' | 'receipts' | 'vat' | 'openCardRefundCents' | 'depositsCents' | 'withdrawalsCents' | 'cashFlowCents'> & {
  sales: Gross
  reversals: Gross
  total: Gross
  payments: (Omit<DailyReport['payments'][number], 'reversalCents'> & { reversalsCents: number })[]
  cashMovements: DailyReport['movements']
  shifts: StoredShift[]
}

function book(command: string, request: object) {
  return invoke<StoredShift>(command, { request }).then(shift)
}

export const operations: OperationsStorage = {
  staff: {
    time: {
      entries: employeeId => invoke('time_entries', { employeeId }),
      record: request => invoke('record_time', { request }),
    },
    list: () => invoke('list_employees'),
    save: request => invoke('save_employee', { request }),
    verify: (id, pin) => invoke('verify_employee_pin', { id, pin }),
  },
  settings: {
    get: () => invoke('get_settings'),
    save: (requestId, settings) => invoke('save_settings', { requestId, settings }),
  },
  fiscal,
  recovery: {
    exportProtected: (destination, password) => invoke('export_protected', { destination, password }),
    inspectProtected: (source, password) => invoke('inspect_protected', { source, password }),
    restoreProtected: (source, password, expected) => invoke('restore_protected', { source, password, expected }),
  },
  movementJournal: {
    read: () => invoke('pending_movement'),
    prepare: request => invoke('prepare_movement', { request }),
    acknowledge: (requestId, booked) => invoke('acknowledge_movement', { requestId, booked }),
  },
  async getShift() {
    const current = await invoke<StoredShift | null>('get_shift')
    return current && shift(current)
  },
  async listShifts() {
    const result: Shift[] = []
    for (;;) {
      const page = await invoke<{ shifts: StoredShift[], hasMore: boolean }>('list_shifts', {
        beforeId: result.at(-1)?.shiftId,
      })
      result.push(...page.shifts.map(shift))
      if (!page.hasMore) return result
    }
  },
  openShift: (requestId, openingCents, employeeId, cashCounts) => book('open_shift', { requestId, openingCents, employeeId, cashCounts }),
  cashMovement: (requestId, shiftId, kind, amountCents, reason, employeeId) =>
    book('cash_movement', { requestId, shiftId, kind, amountCents, reason, employeeId }),
  closeShift: (requestId, shiftId, countedCents, employeeId, cashCounts, foreignCounts) => book('close_shift', { requestId, shiftId, countedCents, employeeId, cashCounts, foreignCounts }),
  dailyReport: date => operations.periodReport!({ from: date, to: date, detail: true }),
  async periodReport({ from: date, to, employeeId, detail }) {
    const row = await invoke<StoredReport>('daily_report', { from: date, to, employeeId, detail })
    return {
      ...row,
      date, endDate: to,
      fiscal: row.fiscal,
      generatedAt: new Date().toISOString(),
      sales: { count: row.sales.count, amountCents: row.sales.grossCents },
      reversals: { count: row.reversals.count, amountCents: row.reversals.grossCents },
      revenueCents: row.total.grossCents,
      payments: row.payments.map(p => ({ ...p, reversalCents: p.reversalsCents })),
      movements: row.cashMovements,
      shifts: row.shifts.map(shift),
    }
  },
  exportCsv: (filename, content) => invoke('export_csv', { filename, content }),
  business: () => invoke('business'),
  saveBusiness: business => invoke('save_business', { business }),
}
