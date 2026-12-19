import type { SaleHistoryEntry, SaleRecord, SaleReversal } from './types'

const vienna = new Intl.DateTimeFormat('de-AT', {
  timeZone: 'Europe/Vienna', dateStyle: 'medium', timeStyle: 'short',
})

/** Formatiert einen ISO-Zeitpunkt in österreichischer Zeit (Europe/Vienna). */
export function formatViennaTime(value: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) return value
  return vienna.format(date)
}

function cardRefundCentsOf(record: SaleRecord): number {
  return record.payments
    .filter(payment => payment.method === 'card')
    .reduce((sum, payment) => sum + payment.amountCents, 0)
}

export function historyEntries(records: readonly SaleRecord[]): SaleHistoryEntry[] {
  const byId = new Map(records.map(record => [record.saleId, record]))
  return records
    .filter(record => !record.isReversal)
    .sort((a, b) => b.saleId - a.saleId)
    .map(record => {
      // Das Backend liefert die Gegenbuchung eingebettet mit; dadurch bleibt
      // sie auch auflösbar, wenn der Stornodatensatz auf einer anderen Seite liegt.
      const embedded = record.reversal
      const reversalRecord = record.reversedBySaleId
        ? byId.get(record.reversedBySaleId)
        : undefined
      let reversal: SaleReversal | null = null
      if (embedded) {
        reversal = {
          saleId: embedded.saleId,
          fiscalNumber: embedded.fiscalNumber,
          createdAt: embedded.createdAt,
          totalCents: embedded.totalCents,
          reason: embedded.reason ?? record.reversalReason ?? '',
          cardRefundCents: embedded.cardRefundCents,
          cardRefundConfirmed: embedded.cardRefundConfirmed,
        }
      } else if (reversalRecord) {
        const cardRefundCents = cardRefundCentsOf(record)
        reversal = {
          saleId: reversalRecord.saleId,
          fiscalNumber: reversalRecord.fiscal?.receiptId,
          createdAt: reversalRecord.createdAt,
          totalCents: reversalRecord.totalCents,
          reason: reversalRecord.reversalReason ?? record.reversalReason ?? '',
          cardRefundCents,
          cardRefundConfirmed: cardRefundCents === 0,
        }
      }
      return {
        ...record,
        timestamp: formatViennaTime(record.createdAt),
        reversed: record.isReversed,
        reversalReason: reversal?.reason ?? record.reversalReason ?? undefined,
        reversal,
      }
    })
}
