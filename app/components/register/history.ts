import type { SaleHistoryEntry, SaleRecord } from './types'

const vienna = new Intl.DateTimeFormat('de-AT', {
  timeZone: 'Europe/Vienna', dateStyle: 'medium', timeStyle: 'short',
})

export function historyEntries(records: SaleRecord[]): SaleHistoryEntry[] {
  const byId = new Map(records.map(record => [record.saleId, record]))
  return records.filter(record => !record.isReversal)
    .sort((a, b) => b.saleId - a.saleId)
    .map(record => {
      const reversal = record.reversedBySaleId ? byId.get(record.reversedBySaleId) : undefined
      return {
        ...record,
        timestamp: vienna.format(new Date(record.createdAt)),
        reversed: record.isReversed,
        reversalReason: reversal?.reversalReason ?? undefined,
        reversal: reversal && {
          saleId: reversal.saleId,
          timestamp: vienna.format(new Date(reversal.createdAt)),
          totalCents: reversal.totalCents,
        },
      }
    })
}
