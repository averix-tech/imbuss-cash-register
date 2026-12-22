/* global console, Event, sessionStorage, window, location, localStorage */
// Bundled only by the capture runner and injected before Nuxt boots.
import { createDefaultCatalog } from '../../../app/domain/catalog'
import { calculateOrderSummary, createSaleRequest, createSaleResult } from '../../../app/domain/register'

const mode = location.search.slice(1)
const team = ['team', 'staff', 'full', 'print'].includes(mode)
const tested = ['full', 'print'].includes(mode)
const production = ['pin', 'live', 'outage', 'recovered'].includes(mode)
const closed = ['demo', 'welcome', 'team', 'saving', 'printers', 'business'].includes(mode)
const business = { name: 'Stand West', address: 'Testweg 1', registerId: 'DEMO-1' }
const createdAt = '2026-12-22T10:50:00Z'
const drawer = mode === 'drawer' ? { total: 2, manual: 1, withSale: 1 } : { total: 0, manual: 0, withSale: 0 }
const shift = {
  shiftId: 1,
  openedAt: '2026-12-22T08:00:00Z',
  isOpen: !closed,
  closedAt: null,
  countedCents: null,
  differenceCents: null,
  movements: [],
  openingCents: 10000,
  expectedCents: 10000,
  cashSalesCents: 0,
  cashRefundsCents: 0,
  depositsCents: 0,
  withdrawalsCents: 0,
  tipCents: 0,
  openCardRefundCount: 0,
  openCardRefundCents: 0,
  drawer,
  openedByName: team ? 'Anton' : null,
}
const settings = {
  keyboard: 'auto',
  receiptPrint: mode === 'print' ? 'direct' : 'dialog',
  automatic: mode === 'print' ? 'always' : 'never',
  kitchen: 'never',
  currencies: mode === 'usd' ? [{ code: 'USD', name: 'US-Dollar', rate: 9200, active: true }] : [],
}
const people = ['Anton', 'Berta', 'Emil'].map((name, i) => ({
  name,
  id: name,
  active: i !== 2,
  hasPin: i === 1,
  role: i ? 'mitarbeiter' : 'leitung',
}))
const entries = []
function record({ kind }) {
  const at = ['07:45', '10:00', '10:15', '11:00'][entries.length]
  entries.push({
    kind,
    at: '2026-12-22T' + at + ':00Z',
    id: entries.length + 1,
    employeeName: 'Anton',
    recordedById: 'Anton',
    note: '',
    replacesId: null,
  })
}
if (team && mode !== 'team') record({ kind: 'in' })
const fiscal = {
  mode: production ? 'production' : 'setup',
  signerOptions: [{ id: 'atrust', label: 'Signaturkarte im Kartenleser', offline: true }],
  cardPin: { configured: production && mode !== 'pin', sessionOnly: false },
  due: { monthly: null, annual: null },
  annualVerificationPending: null,
  outage:
    mode !== 'outage'
      ? null
      : { since: '2026-12-19T09:00:00Z', reason: 'Leser offline', unsignedReceipts: 3, detected: true },
  business: production ? business : null,
  registerId: production ? business.registerId : null,
  signer: production ? { optionId: 'atrust', state: 'ok' } : null,
  startReceipt: production ? { kind: 'start', receiptNumber: '1', createdAt, totalCents: 0 } : null,
  lastDepExportAt: production ? createdAt : null,
}
// F02 edits a saved profile before the start receipt locks the business fields.
if (mode === 'business') {
  fiscal.business = { name: business.name, address: business.address, taxNumber: '12-345/6789' }
  fiscal.registerId = business.registerId
}
let catalog = mode === 'menu' ? JSON.parse(sessionStorage.catalog) : createDefaultCatalog()
let parked = []
let sale
let config = { printer: tested ? 'Test' : '', drawerEnabled: tested }

function book(request) {
  if (mode === 'blocked') throw window.fullMessage
  const result = createSaleResult(request, 1)
  sale = {
    ...request,
    ...result,
    createdAt,
    business,
    isReversal: false,
    reversalOfSaleId: null,
    cardRefundConfirmedAt: null,
    isReversed: false,
    vatBreakdown: calculateOrderSummary(request).vatGroups,
    employeeName: request.employeeId,
  }
  const cash = request.payments.find((p) => p.method === 'cash')
  if (cash?.foreign) shift.foreign = { USD: { units: 1000, euroCents: 920 } }
  shift.cashSalesCents = cash?.amountCents ?? 0
  shift.expectedCents += shift.cashSalesCents - (shift.foreign?.USD.euroCents ?? 0)
  return result
}

function report({ detail, employeeId }) {
  const grossCents = sale.totalCents
  const totals = { count: 1, grossCents }
  const zero = { grossCents: 0, vatCents: 0, netCents: 0 }
  const articles = sale.lines.map((line) => ({
    name: line.name,
    quantity: line.quantity,
    grossCents: line.unitPriceCents,
    id: line.productId,
  }))
  const menu = sale.lines.some((line) => line.bundleName)
  const group = (name, amount, quantity = 1) => ({ id: name, name, quantity, grossCents: amount })
  const journal = [
    ['shift_open', shift.openedAt, 10000],
    ['sale', createdAt, grossCents],
    ['shift_close', shift.closedAt, shift.expectedCents],
  ]
    .filter(([, at]) => at)
    .map(([kind, at, amount], i) => ({
      entryId: i + 1,
      createdAt: at,
      kind,
      shiftId: 1,
      saleId: i === 1 ? 1 : null,
      movementId: null,
      amountCents: amount,
      cashCents: i === 1 ? amount : 0,
      tipCents: 0,
    }))
  return {
    detail,
    drawer,
    checkedReceipts: 1,
    journalGross: grossCents,
    employeeName: employeeId,
    sales: totals,
    total: totals,
    reversals: { count: 0, grossCents: 0 },
    payments: [{ method: 'cash', salesCents: grossCents, reversalsCents: 0, totalCents: grossCents }],
    cashFlowCents: grossCents,
    cashMovements: [],
    depositsCents: 0,
    withdrawalsCents: 0,
    tipCents: 0,
    openCardRefundCents: 0,
    cardRefundsConfirmedCents: 0,
    confirmedCardRefunds: [],
    vat: sale.vatBreakdown.map(({ vatRate, ...total }) => ({ vatRate, total, sales: total, reversals: zero })),
    groups: [group('Speisen', menu ? 790 : 490, menu ? 2 : 1), group('Getränke', menu ? 260 : 290)],
    articles,
    bundles: menu ? [group('Mittagsmenü', 700)] : [],
    openPrices: menu ? [group('Suppe', 350)] : [],
    operators: team
      ? [{ employeeId: 'Anton', name: 'Anton', sales: 1, revenue: grossCents, reversals: 0, reversalCents: 0 }]
      : [],
    receipts: detail ? [{ ...sale, shiftId: 1, cashCents: grossCents, cardCents: 0, tipCents: 0 }] : [],
    shifts: detail ? [shift] : [],
    journal: detail ? journal : [],
  }
}

function recover() {
  if (mode !== 'recovered') return null
  const request = createSaleRequest(
    ['Käsekrainer', 'Bosna', 'Dürüm', 'Pommes'].map((name, i) => ({
      productId: 'p' + i,
      name,
      quantity: 1 + (i % 2),
      unitPriceCents: 390 + 10 * i,
      lineId: 'l' + i,
      extras: [],
      note: '',
      vatRate: 10,
    })),
    'neustart',
  )
  return { request, result: createSaleResult(request, 128) }
}

const commands = {
  continuity: () =>
    mode === 'hold'
      ? { mode: 'hold', hold: 'transfer', evidence: 'lastReceipt', fiscalReceipts: 3 }
      : { mode: 'productive' },
  recover_checkout: recover,
  maintain_backup: () => ({ overdue: false, failed: false }),
  get_catalog: () => catalog,
  save_catalog: (args) => {
    catalog = { ...args.catalog, revision: catalog.revision + 1 }
    sessionStorage.catalog = JSON.stringify(catalog)
    return catalog
  },
  get_settings: () => settings,
  save_settings: (args) => (mode === 'saving' ? new Promise(() => {}) : Object.assign(settings, args.settings)),
  get_shift: () => (shift.isOpen ? shift : null),
  list_shifts: () => ({ shifts: shift.closedAt ? [shift] : [], hasMore: false }),
  pending_movement: () => null,
  prepare_movement: () => {},
  acknowledge_movement: () => {},
  cash_movement: ({ request }) => {
    shift.movements.push({ ...request, movementId: 1, createdAt })
    shift.expectedCents += request.amountCents
    shift.depositsCents += request.amountCents
    return shift
  },
  close_shift: ({ request }) =>
    Object.assign(shift, {
      isOpen: false,
      closedAt: new Date().toISOString(),
      countedCents: request.countedCents,
      differenceCents: request.countedCents - shift.expectedCents,
      closedByName: 'Anton',
    }),
  daily_report: report,
  list_employees: () => (team ? people : []),
  verify_employee_pin: () => {},
  time_entries: ({ employeeId }) => (employeeId === 'Anton' ? entries : []),
  record_time: ({ request }) => record(request),
  business: () => business,
  fiscal: ({ request }) => {
    if (request.action === 'status') return fiscal
    throw Error('Unexpected fiscal action ' + request.action)
  },
  get_device_config: () => config,
  save_device_config: (args) => {
    config = args.config
  },
  get_device_tested: () => tested,
  set_device_tested: () => {},
  list_printers: () => (mode === 'printers' ? ['Test 1', 'Test 2'] : []),
  test_printer: () => {},
  open_drawer: () => {},
  print_receipt: () => {
    throw 'Testdruck fehlgeschlagen'
  },
  payment_config: () => ({
    provider: mode === 'full' ? 'stripe' : 'manual',
    merchant: '',
    terminal: '',
    test: false,
  }),
  payment_terminal: ({ action }) =>
    mode === 'full'
      ? {
          provider: 'stripe',
          status: action === 'status' ? 'new' : 'unknown',
          reference: '',
          message: 'Status unbekannt',
        }
      : { provider: 'manual', status: 'manual' },
  park_order: ({ order }) => {
    parked = [order]
    return order
  },
  list_parked_orders: () => parked,
  reserve_payment: ({ request }) => request.requestId,
  confirm_card: () => {},
  save_demo_sale: ({ request }) => book(request),
  get_receipt: () => sale,
  list_sales: () => ({ sales: sale ? [sale] : [], hasMore: false }),
  search_sales: () => commands.list_sales(),
  reverse_sale: ({ requestId, reason }) => {
    const result = { requestId, saleId: 2, totalCents: -sale.totalCents, changeCents: -sale.changeCents }
    sale.isReversed = true
    sale.reversal = { ...result, createdAt, reason, cardRefundCents: 280, cardRefundConfirmed: false }
    return result
  },
  inspect_protected: () => ({
    createdAt,
    generation: 4,
    registerId: 'DEMO-1',
    lastFiscalReceipt: '3',
    salesCount: 3,
    parkedCount: 2,
  }),
}

localStorage.clear()
if (mode !== 'welcome') localStorage.setItem('imbuss.setup.v1', JSON.stringify({ seen: true, shift: !closed }))
window.isTauri = true
window.__TAURI_INTERNALS__ = {
  async invoke(name, args) {
    if (!Object.hasOwn(commands, name)) {
      console.error('Unmocked command ' + name)
      throw Error(name)
    }
    return JSON.parse(JSON.stringify((await commands[name](args)) ?? null))
  },
}
window.print = () => window.dispatchEvent(new Event('afterprint'))
