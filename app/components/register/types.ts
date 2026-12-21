import type { TerminalState } from '../payments/types'
import type { OperationsStorage } from '../operations/types'
import type { FiscalReceipt, ReceiptBusiness, HistorySearch } from '../receipts/receipt'
import type { Catalog } from '../../domain/catalog'
import type { ParkedOrder, Payment, ProductExtra, SaleLine, SaleRequest, SaleResult, VatBreakdown } from '../../domain/register'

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
  employeeId?: string
  saleId: number
  reason: string
}

export type SaleReversal = {
  fiscalNumber?: string | null
  saleId: number
  createdAt: string
  totalCents: number
  reason: string
  cardRefundCents: number
  cardRefundConfirmed: boolean
}

export type SaleHistoryEntry = {
  employeeId?: string | null
  employeeName?: string | null
  terminal?: TerminalState | null
  fiscal?: FiscalReceipt | null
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
  reversal?: SaleReversal | null
  vatBreakdown?: VatBreakdown[]
}

export type SaleRecord = Omit<SaleHistoryEntry, 'timestamp' | 'reversed' | 'reversalReason' | 'reversal'> & {
  createdAt: string
  isDemoBarSale?: boolean
  parkedOrderId?: string | null
  isReversal: boolean
  reversalOfSaleId?: number | null
  isReversed: boolean
  reversalReason: string | null
  reversedBySaleId: number | null
  reversal?: SaleReversal | null
  /** Signierter RKSV-Beleg. Fehlt bei Demo-Altbelegen aus der Zeit vor der Inbetriebnahme. */
  fiscal?: FiscalReceipt | null
}

export type SalePage = {
  sales: SaleRecord[]
  hasMore: boolean
}

export type CardMode = 'manual' | 'terminal'

export type RegisterStorage = {
  terminal?: import('../payments/desktop').TerminalApi
  devices?: import('../devices/types').DeviceStorage
  operations?: OperationsStorage
  getReceipt?: (saleId: number) => Promise<SaleRecord & { business: ReceiptBusiness }>
  searchSales?: (query: HistorySearch, beforeId?: number) => Promise<SalePage>
  maintainBackup?: () => Promise<{ overdue: boolean, failed: boolean, cleanupFailed?: boolean }>
  getCatalog?: () => Promise<Catalog>
  saveCatalog?: (catalog: Catalog) => Promise<Catalog>
  reserve: (request: SaleRequest, previousId: string | null, cardMode?: CardMode) => Promise<string>
  confirmCard: (requestId: string) => Promise<void>
  release: (requestId: string) => Promise<string | null>
  park: (order: ParkedOrder) => Promise<ParkedOrder>
  listParked: () => Promise<ParkedOrder[]>
  discard: (id: string) => Promise<void>
  listSales: (beforeId?: number) => Promise<SalePage>
  reverse: (requestId: string, payload: StornoPayload) => Promise<SaleResult>
  confirmRefund: (reversalSaleId: number) => Promise<void>
}
