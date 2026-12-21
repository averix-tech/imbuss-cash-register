import type { MovementJournal } from './movementJournal'
import type { ReceiptBusiness } from '../receipts/receipt'
import type { PaymentMethod, VatRate } from '../../domain/register'

/** Art einer Kassenbewegung außerhalb von Verkäufen. */
export type CashMovementKind = 'deposit' | 'withdrawal'

/** Bereiche des Kassenbetriebsdialogs. */
export type OperationsTab = 'staff' | 'settings' | 'shift' | 'movement' | 'report' | 'business' | 'fiscal' | 'backup'

/** Gespeicherte Einlage oder Entnahme. Beträge sind immer positive ganze Cent. */
export type CashMovement = {
  employeeId?: string | null
  employeeName?: string | null
  movementId: number
  /** Buchungs-ID der Anfrage, mit der die Bewegung gespeichert wurde. */
  requestId: string
  shiftId: number
  /** ISO-Zeitpunkt (UTC). */
  createdAt: string
  kind: CashMovementKind
  amountCents: number
  reason: string
}

/**
 * Bargeldsalden einer Schicht in ganzen Cent. Alle Teilbeträge außer dem Trinkgeldsaldo sind
 * nichtnegativ; das Vorzeichen ergibt sich aus der Bezeichnung.
 * expectedCents = openingCents + depositCents − withdrawalCents
 *                 + cashSalesCents − cashRefundCents + tipCents
 */
export type ShiftTotals = {
  foreignCents?: number
  tipCents: number
  openingCents: number
  depositCents: number
  withdrawalCents: number
  /** Tatsächlich in der Lade verbliebene Baranteile der Verkäufe (ohne Rückgeld). */
  cashSalesCents: number
  /** Bar ausgezahlte Stornobeträge. */
  cashRefundCents: number
  expectedCents: number
}

export type ShiftStatus = 'open' | 'closed'

/** Schicht mit Kassensturzdaten. Bei offener Schicht sind die Abschlussfelder null. */
export type CashCounts = Record<number, number>
export type Shift = {
  foreign?: import('../../domain/currency').Holdings
  openingCounts?: CashCounts
  closingCounts?: CashCounts
  drawer?: DrawerCounts
  openedById?: string | null
  openedByName?: string | null
  closedById?: string | null
  closedByName?: string | null
  openCardRefundCents: number
  openCardRefundCount: number
  openRequestId: string
  closeRequestId: string | null
  shiftId: number
  status: ShiftStatus
  /** ISO-Zeitpunkt (UTC). */
  openedAt: string
  openingCents: number
  closedAt: string | null
  /** Gezählter Istbestand beim Abschluss. */
  countedCents: number | null
  /** Beim Abschluss festgeschriebener Sollbestand. */
  expectedCents: number | null
  /** countedCents − expectedCents: negativ = Fehlbetrag, positiv = Überschuss. */
  differenceCents: number | null
  totals: ShiftTotals
  movements: CashMovement[]
}

/** Anzahl und Betrag einer Belegart. Stornobeträge sind negativ. */
export type ReportAmounts = {
  count: number
  amountCents: number
}

/** Saldo je Zahlungsart. reversalCents ist negativ, totalCents = salesCents + reversalCents. */
export type PaymentTotal = {
  method: PaymentMethod
  salesCents: number
  reversalCents: number
  totalCents: number
}

export type VatAmounts = {
  netCents: number
  vatCents: number
  grossCents: number
}

/** USt-Gruppe eines Tages, Verkäufe und Stornos getrennt. */
export type VatTotal = {
  vatRate: VatRate
  sales: VatAmounts
  reversals: VatAmounts
  total: VatAmounts
}

/** Ein Beleg des Tages (Verkauf oder Storno) mit gespeicherten Zahlungsanteilen. */
export type ReportReceipt = {
  terminal?: import('../payments/types').TerminalState
  tipCents: number
  shiftId: number | null
  cardRefundConfirmedAt: string | null
  saleId: number
  createdAt: string
  isReversal: boolean
  reversalOfSaleId: number | null
  totalCents: number
  cashCents: number
  cardCents: number
}

export type JournalKind =
  | 'sale'
  | 'reversal'
  | 'card_refund'
  | 'shift_open'
  | 'deposit'
  | 'withdrawal'
  | 'shift_close'

/**
 * Unveränderliche Journalzeile. amountCents ist der vorzeichenbehaftete Betrag
 * des Vorgangs, cashCents die tatsächliche Bargeldbewegung in der Lade.
 */
export type JournalEntry = {
  tipCents: number
  entryId: number
  createdAt: string
  kind: JournalKind
  shiftId: number | null
  saleId: number | null
  movementId: number | null
  amountCents: number
  cashCents: number
}

/** Tagesbericht für einen Kalendertag in Europe/Vienna. */
export type ReportPeriod = { from: string, to: string, employeeId?: string, detail: boolean }
export type ItemTotal = { id: string | null, name: string, quantity: number, grossCents: number }
export type DailyReport = {
  foreign?: import('../../domain/currency').Holdings
  endDate?: string
  employeeName?: string | null
  detail?: boolean
  checkedReceipts?: number
  journalGross?: number
  groups?: ItemTotal[]
  articles?: ItemTotal[]
  bundles?: ItemTotal[]
  openPrices?: ItemTotal[]
  operators?: { employeeId: string, name: string, sales: number, revenue: number, reversals: number, reversalCents: number }[]
  drawer?: DrawerCounts
  fiscal?: boolean
  openCardRefundCents: number
  cardRefundsConfirmedCents: number
  confirmedCardRefunds: { saleId: number, confirmedAt: string, amountCents: number }[]
  tipCents: number
  /** YYYY-MM-DD in Europe/Vienna. */
  date: string
  /** ISO-Zeitpunkt der Erstellung. */
  generatedAt: string
  sales: ReportAmounts
  reversals: ReportAmounts
  /** Umsatz = sales.amountCents + reversals.amountCents. */
  revenueCents: number
  depositsCents: number
  withdrawalsCents: number
  cashFlowCents: number
  payments: PaymentTotal[]
  vat: VatTotal[]
  receipts: ReportReceipt[]
  movements: CashMovement[]
  /** Am Tag eröffnete oder abgeschlossene Schichten. */
  shifts: Shift[]
  journal: JournalEntry[]
}

export type Settings = {
  currencies?: import('../../domain/currency').Currency[]
  keyboard: 'auto' | 'always' | 'off'
  receiptPrint?: 'dialog' | 'direct'
  automatic?: 'always' | 'never' | 'byMethod' | 'fromAmount'
  cash?: boolean
  card?: boolean
  minCents?: number
  kitchen?: 'always' | 'never'
}

/**
 * Adapter für Schichten, Kassenbewegungen und Tagesberichte. Die Oberfläche
 * greift ausschließlich über diese Schnittstelle auf Speicher und Dateien zu.
 * requestId ist eine Buchungs-ID: Wiederholungen mit derselben ID dürfen nicht
 * doppelt buchen und liefern das bereits gespeicherte Ergebnis.
 */
export type OperationsStorage = {
  staff?: import('../staff/staff').StaffStorage
  settings?: {
    get: () => Promise<Settings>
    save: (requestId: string, settings: Settings) => Promise<void>
  }
  recovery?: import('../recovery/types').RecoveryStorage
  fiscal?: import('../fiscal/types').FiscalStorage
  movementJournal?: MovementJournal
  business?: () => Promise<ReceiptBusiness>
  saveBusiness?: (business: ReceiptBusiness) => Promise<void>
  /** Aktuell offene Schicht oder null. */
  getShift: () => Promise<Shift | null>
  /** Abgeschlossene Schichten, neueste zuerst. */
  listShifts: () => Promise<Shift[]>
  openShift: (requestId: string, openingCents: number, employeeId?: string, cashCounts?: CashCounts) => Promise<Shift>
  /** Liefert die aktualisierte offene Schicht. amountCents ist immer positiv. */
  cashMovement: (
    requestId: string,
    shiftId: number,
    kind: CashMovementKind,
    amountCents: number,
    reason: string,
    employeeId?: string,
  ) => Promise<Shift>
  /** Liefert die abgeschlossene Schicht mit festgeschriebenem Soll, Ist und Differenz. */
  closeShift: (requestId: string, shiftId: number, countedCents: number, employeeId?: string, cashCounts?: CashCounts, foreignCounts?: Record<string, number>) => Promise<Shift>
  /** date: YYYY-MM-DD in Europe/Vienna. */
  periodReport?: (period: ReportPeriod) => Promise<DailyReport>
  dailyReport: (date: string) => Promise<DailyReport>
  /** Speichert die CSV-Datei. Liefert den Speicherort oder null bei Abbruch. */
  exportCsv: (filename: string, content: string) => Promise<string | null>
}

export type DrawerCounts = { total: number, withSale: number, manual: number }
