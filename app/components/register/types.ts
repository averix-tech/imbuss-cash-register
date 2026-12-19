import type { ParkedOrder, Payment, ProductExtra, SaleLine, SaleResult, VatBreakdown } from '../../domain/register'

export type LineUpdate = {
  lineId: string
  extras: ProductExtra[]
  note: string
}

export type OrderOptionsValue = {
  note: string
  discountCents: number
}

export type StornoPayload = {
  saleId: number
  reason: string
}

export type SaleHistoryEntry = {
  saleId: number
  requestId?: string
  timestamp?: string
  lines: readonly SaleLine[]
  note?: string
  discountCents?: number
  payments: readonly Payment[]
  totalCents: number
  changeCents?: number
  reversed?: boolean
  reversalReason?: string
  reversal?: { saleId: number, timestamp: string, totalCents: number }
  vatBreakdown?: VatBreakdown[]
}

export type SaleRecord = Omit<SaleHistoryEntry, 'timestamp' | 'reversed' | 'reversalReason' | 'reversal'> & {
  createdAt: string
  isReversal: boolean
  isReversed: boolean
  reversalReason: string | null
  reversedBySaleId: number | null
}

export type RegisterStorage = {
  park: (order: ParkedOrder) => Promise<ParkedOrder>
  listParked: () => Promise<ParkedOrder[]>
  listSales: () => Promise<SaleRecord[]>
  reverse: (requestId: string, payload: StornoPayload) => Promise<SaleResult>
}
