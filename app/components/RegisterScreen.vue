<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { ChefHat, Store, Clock3, History, KeyRound, LayoutGrid, PauseCircle, ReceiptText, ShieldAlert, StickyNote, Trash2, Wallet } from '@lucide/vue'
import '@fontsource-variable/dm-sans'
import { createDefaultCatalog, normalizeCatalog, type Product, type Catalog } from '../domain/catalog'
import SetupGuide, { type SetupTarget } from './setup/SetupGuide.vue'
import { useSetup } from './setup/progress'
import { deviceErrorText, DEVICE_TIMEOUT_TEXT, DEVICE_TIMEOUTS, isQueueUnclear, withTimeout } from './devices/types'
import DevicesPanel from './devices/DevicesPanel.vue'
import CatalogManager from './catalog/CatalogManager.vue'
import {
  addBundle, matchesBundle, addProduct, calculateOrderSummary, calculateTotalCents, countItems, createOrderDraft, createParkedOrder, createRequestId,
  createSaleRequest, createSaleResult, formatEuro, incrementLine, matchesProduct, removeLine, rateForSelection,
  type Checkout, type OrderDraft, type ParkedOrder, type Payment, type SaleLine,
  type SaleRequest, type SaleResult,
} from '../domain/register'
import type { CardMode, LineUpdate, OrderOptionsValue, RegisterStorage, SaleRecord, SaleHistoryEntry, StornoPayload } from './register/types'
import { historyEntries } from './register/history'
import OpenPrice from './register/OpenPrice.vue'
import OrderList from './register/OrderList.vue'
import ProductGrid from './register/ProductGrid.vue'
import LineEditor from './register/LineEditor.vue'
import OrderOptions from './register/OrderOptions.vue'
import ParkedOrders from './register/ParkedOrders.vue'
import SettlementDialog from './register/SettlementDialog.vue'
import { automaticRefund, providerLabels, type Provider, type TerminalState } from './payments/types'
import TerminalSettings from './payments/TerminalSettings.vue'
import PaymentDialog from './register/PaymentDialog.vue'
import OperationsDialog from './operations/OperationsDialog.vue'
import ReceiptDialog from './receipts/ReceiptDialog.vue'
import { automaticJobs, receiptRows, formatReceiptTime, type HistorySearch, type ReceiptBusiness, type ReceiptMode } from './receipts/receipt'
import { cardPinMissing } from './fiscal/fiscal'
import type { FiscalOutage } from './fiscal/types'
import OperatorSwitch from './staff/OperatorSwitch.vue'
import { provideStaff } from './staff/staff'
import TouchInputHost from './touch/TouchInputHost.vue'
import type { Settings, OperationsTab } from './operations/types'
import SalesHistory from './register/SalesHistory.vue'
import type { OpenDraft } from './recovery/types'

const emit = defineEmits<{ restored: [] }>()
const props = defineProps<{
  storage?: RegisterStorage
  recoverCheckout?: () => Promise<Checkout | null>
  saveSale: (request: SaleRequest, previousId: string | null) => Promise<SaleResult>
}>()

const staff = provideStaff(props.storage?.operations?.staff)
const setup = useSetup(props.storage?.devices)
const deviceBusy = ref(false)
const devicePending = ref(false)
const warnOnClose = ref(false)
const demoConfirmed = ref(false)
function closeDevices() {
  if (deviceBusy.value) return
  if (devicePending.value && !warnOnClose.value) {
    warnOnClose.value = true
    return
  }
  devicePending.value = warnOnClose.value = false
  closeDialog()
}
const drawerAvailable = ref(false)
const drawerNotice = ref('')
let returnToGuide = false

function navigateSetup(target: SetupTarget) {
  if (target === 'shift' && !demoConfirmed.value) return
  setup.mark('seen')
  returnToGuide = target === 'business' || target === 'catalog' || target === 'devices'
  opsTab.value = undefined
  error.value = ''
  if (target === 'catalog' || target === 'devices') modal.value = target
  else {
    opsTab.value = target
    modal.value = 'operations'
  }
  guardTransition()
}

function openTool(target: 'setup' | 'devices' | 'terminal') {
  opsTab.value = undefined
  returnToGuide = false
  modal.value = target
  guardTransition()
  void updateFiscal()
}

// Ein bewusster Impuls nach einer neuen Barbuchung, nie beim Wiederanlauf
// oder aus dem Belegdruck. Auch bei unklarer Rückmeldung nicht erneut senden.
async function openDrawer(manual = false) {
  const devices = props.storage?.devices
  if (!devices || (!manual && !drawerAvailable.value) || staff.required.value || locked.value || !setup.tested.value || !setup.config.value?.drawerEnabled) return
  drawerAvailable.value = false
  busy.value = true
  drawerNotice.value = 'Lade wird geöffnet …'
  try {
    await withTimeout(devices.openDrawer(false, {
      requestId: createRequestId(), saleId: manual ? undefined : lastReceipt.value?.saleId, employeeId: staff.operator.value?.id,
    }), DEVICE_TIMEOUTS.drawer, DEVICE_TIMEOUT_TEXT.drawer)
    drawerNotice.value = 'Öffnung der Lade prüfen.'
  } catch (problem) {
    drawerNotice.value = (manual ? '' : 'Bereits gebucht. ') + deviceErrorText(problem)
    if (isQueueUnclear(problem)) {
      setup.confirmed.value = false
      setup.mark('queue', 'drawer')
      drawerNotice.value += ' Lade beaufsichtigen. Unter Schicht → Geräte die Warteschlange prüfen.'
      void devices.setDeviceTested(setup.config.value, false).catch(() => {
        drawerNotice.value += ' Gerätetest konnte nicht zurückgesetzt werden.'
      })
    }
  } finally {
    busy.value = false
  }
}

const clock = new Intl.DateTimeFormat('de-AT', {
  timeZone: 'Europe/Vienna', hour: '2-digit', minute: '2-digit',
})
const calendar = new Intl.DateTimeFormat('de-AT', {
  timeZone: 'Europe/Vienna', weekday: 'short', day: '2-digit', month: '2-digit', year: 'numeric',
})
let timer: ReturnType<typeof setInterval>
let backupTimer: ReturnType<typeof setInterval>
const mode = ref('Demomodus')
const fiscalBlocked = ref(false)
const commissioned = ref(false)
const closed = ref(false)
const currentTime = ref(Date.now())
const hint = ref('Nur für Tests · Kein gültiger Kassenbeleg')
/** Vom Backend bestätigter Signaturausfall; bleibt bei fehlgeschlagener Statusabfrage als letzter Stand stehen. */
const fiscalOutage = ref<FiscalOutage | null>(null)
/**
 * Produktivkasse mit A-Trust-Karte, aber ohne geprüfte PIN (z. B. nach einem
 * Neustart bei reiner Sitzungsspeicherung). Jeder Verkauf würde unsigniert:
 * reguläres Kassieren bleibt gesperrt, bis die PIN unter Schicht → RKSV
 * eingegeben ist. Ein bereits gemeldeter Signaturausfall hat Vorrang.
 */
const pinMissing = ref(false)
/** Ab dieser Dauer muss der Ausfall in FinanzOnline gemeldet werden. */
const OUTAGE_NOTICE_HOURS = 48
const outageOverdue = computed(() => !!fiscalOutage.value
  && currentTime.value - Date.parse(fiscalOutage.value.since) > OUTAGE_NOTICE_HOURS * 3_600_000)
/**
 * RKSV-Zustand zur letzten Buchung: checking bis der Status nach der Buchung
 * geladen ist, unsigned bei Signaturausfall, unknown bei fehlgeschlagener Abfrage.
 */
const bookingFiscal = ref<'checking' | 'signed' | 'unsigned' | 'unknown' | null>(null)
let fiscalToken = 0
/** Nur die jüngste Statusantwort darf die Buchungsanzeige aktualisieren. */
async function updateFiscal(): Promise<void> {
  const fiscal = props.storage?.operations?.fiscal
  if (!fiscal) return
  demoConfirmed.value = false
  const token = ++fiscalToken
  try {
    const status = await fiscal.status()
    if (token !== fiscalToken) return
    demoConfirmed.value = status.mode === 'setup' && !status.startReceipt && !status.outage
    setup.fiscalReady.value = status.mode === 'production' && !cardPinMissing(status)
    commissioned.value = !!status.startReceipt || status.mode !== 'setup'
    closed.value = status.mode === 'closed'
    fiscalOutage.value = status.outage
    pinMissing.value = status.mode === 'production' && !status.outage && cardPinMissing(status)
    fiscalBlocked.value = !status.outage && (pinMissing.value || !!status.due.annual || !!status.due.monthly || (!!status.startReceipt && status.mode !== 'production'))
    if (closed.value) {
      mode.value = 'Außer Betrieb'
      hint.value = 'Schlussbeleg und DEP unter Schicht → RKSV'
    } else if (status.outage) {
      mode.value = 'Signaturausfall'
      hint.value = 'Ersatzkasse nutzen · Ausfall unter Schicht → RKSV prüfen'
    } else if (pinMissing.value) {
      mode.value = 'Karten-PIN fehlt'
      hint.value = 'Karten-PIN unter Schicht → RKSV eingeben, dann kassieren'
    } else if (status.mode === 'production') {
      mode.value = 'RKSV aktiv'
      hint.value = status.due.annual || status.due.monthly ? 'Abschluss unter Schicht → RKSV fällig' : 'Kasse ' + status.registerId
    } else if (status.startReceipt) {
      mode.value = 'RKSV offen'
      hint.value = 'Startbeleg unter Schicht → RKSV prüfen'
    } else {
      mode.value = 'Demomodus'
      hint.value = 'Nur für Tests · Kein gültiger Kassenbeleg'
    }
    if (bookingFiscal.value === 'checking') bookingFiscal.value = status.outage ? 'unsigned' : 'signed'
  } catch {
    if (token !== fiscalToken) return
    demoConfirmed.value = false
    pinMissing.value = false
    setup.fiscalReady.value = false
    fiscalBlocked.value = true
    mode.value = 'RKSV unklar'
    hint.value = 'Kassenstatus unter Schicht → RKSV prüfen'
    if (bookingFiscal.value === 'checking') bookingFiscal.value = 'unknown'
  }
}

/**
 * Nach jeder Buchung (Verkauf, Storno, wiederaufgenommener Verkauf) den
 * Fiskalstatus sofort neu laden: Ein dabei erkannter Signaturausfall muss
 * unmittelbar sichtbar werden, nicht erst im RKSV-Bereich.
 */
async function afterBooking(): Promise<void> {
  if (!props.storage?.operations?.fiscal) {
    bookingFiscal.value = null
    return
  }
  bookingFiscal.value = 'checking'
  await updateFiscal()
}

const settings = ref<Settings>({ keyboard: 'auto' })
const opsTab = ref<OperationsTab>()
const fiscalAlertLocked = computed(() => busy.value || !!modal.value || phase.value === 'saving' || phase.value === 'checking')
function openFiscal(): void {
  if (fiscalAlertLocked.value) return
  error.value = ''
  opsTab.value = 'fiscal'
  modal.value = 'operations'
}
const successClass = computed(() => {
  if (bookingFiscal.value === 'unsigned' || bookingFiscal.value === 'unknown') return 'notice--warning'
  if (bookingFiscal.value === 'checking') return 'notice--info'
  return 'notice--success'
})
const backupWarning = ref('')
const checkingBackup = ref(false)

async function bounded<T>(action: Promise<T>, delay = 5000): Promise<T> {
  let timeout: ReturnType<typeof setTimeout> | undefined
  try {
    return await Promise.race([action, new Promise<never>((_, reject) => {
      timeout = setTimeout(() => reject(new Error('Keine Antwort vom lokalen Speicher. Bitte erneut versuchen.')), delay)
    })])
  } finally {
    clearTimeout(timeout)
  }
}

async function checkBackup() {
  if (!props.storage?.maintainBackup || checkingBackup.value) return
  checkingBackup.value = true
  try {
    const status = await bounded(props.storage.maintainBackup(), 60000)
    backupWarning.value = status.failed
      ? (status.overdue ? 'Geprüfte Sicherung überfällig. Speicher prüfen.' : 'Sicherung fehlgeschlagen. Speicher prüfen.')
      : status.cleanupFailed ? 'Sicherung geprüft. Alte Sicherungen konnten nicht entfernt werden. Speicherplatz prüfen.'
        : status.overdue ? 'Überfällige Sicherung wurde nachgeholt und geprüft.' : ''
  } catch {
    backupWarning.value = 'Sicherung überfällig oder ungeprüft. Speicher prüfen.'
  } finally {
    checkingBackup.value = false
  }
}
onMounted(() => {
  timer = setInterval(() => { currentTime.value = Date.now() }, 1000)
  void setup.loadDevices()
  void recover()
  backupTimer = setInterval(() => { void checkBackup() }, 300000)
})
onUnmounted(() => { clearInterval(timer); clearInterval(backupTimer) })

const catalog = shallowRef(createDefaultCatalog())
const openProduct = ref<Product>()
const gridProducts = computed(() => [
  ...catalog.value.products,
  ...(catalog.value.bundles ?? []).map(b => ({ ...b, productId: b.id, unitPriceCents: b.priceCents,
    vatRate: b.items[0]!.vatRate, extras: [] })),
])
function selectProduct(product: Product) {
  const bundle = catalog.value.bundles?.find(b => b.id === product.productId)
  if (bundle) return edit(() => addBundle(draft.value.lines, bundle))
  if (product.openPrice) {
    openProduct.value = product
    modal.value = 'price'
    return
  }
  edit(() => addProduct(draft.value.lines, product))
}
const extrasIds = computed(() => new Set(catalog.value.products.filter(p => p.extras.length).map(p => p.productId)))
const productsById = computed(() => new Map(catalog.value.products.map(p => [p.productId, p])))
const draft = ref<OrderDraft>(createOrderDraft([]))
// Ein Zwischenstand ohne gültige Gesamtsumme hat weder Zahlbetrag noch USt-Aufteilung.
const summary = computed(() => {
  const { lines, discountCents } = draft.value
  if (discountCents > 0) {
    const subtotalCents = calculateTotalCents(lines)
    if (discountCents >= subtotalCents) {
      return { itemCount: countItems(lines), subtotalCents, totalCents: null, vatGroups: [] }
    }
  }
  return calculateOrderSummary(draft.value)
})
const orderBlocked = computed(() => !summary.value.itemCount || summary.value.totalCents === null)
const discountWarning = computed(() => {
  const { itemCount, subtotalCents, totalCents } = summary.value
  if (!itemCount || totalCents !== null) return ''
  const comparison = draft.value.discountCents === subtotalCents ? 'erreicht' : 'übersteigt'
  return `Der Rabatt von ${formatEuro(draft.value.discountCents)} ${comparison} den Bestellwert von ${formatEuro(subtotalCents)}. Bitte Artikel hinzufügen oder den Rabatt verringern.`
})
const parked = ref<ParkedOrder>()
const orders = ref<ParkedOrder[]>([])
const sales = ref<SaleHistoryEntry[]>([])
const phase = ref<'checking' | 'blocked' | 'editing' | 'saving' | 'pending' | 'confirmed'>(
  props.recoverCheckout || props.storage?.getCatalog ? 'checking' : 'editing',
)
const modal = ref<'price' | 'setup' | 'devices' | 'terminal' | 'operations' | 'catalog' | 'park' | 'history' | 'options' | 'line' | 'payment' | 'settlement' | null>(null)
const shiftOpen = ref(false)
const historyQuery = ref<HistorySearch>({ number: '', date: '' })
const lastReceipt = ref<{ saleId: number, mode: 'original' | 'copy', kitchen: boolean }>()
const preview = shallowRef<{ sale: SaleRecord & { business: ReceiptBusiness }, mode: ReceiptMode }>()
const busy = ref(false)
const locked = computed(() => phase.value !== 'editing' || busy.value || !!modal.value)
const selectedLine = ref<SaleLine>()
const historicalIds = computed(() => new Set(draft.value.lines
  .filter(line => line.bundleInstance
    ? !matchesBundle(draft.value.lines, catalog.value.bundles, line)
    : !matchesProduct(line, productsById.value.get(line.productId)))
  .map(line => line.lineId)))
const selectedProduct = computed(() => {
  const line = selectedLine.value
  return line && !historicalIds.value.has(line.lineId) ? productsById.value.get(line.productId) : undefined
})
const success = ref('')
const error = ref('')
const reservation = shallowRef<SaleRequest>()
const recovered = ref(false)
/** Bestätigte Buchung wurde erst beim Wiederanlauf erkannt. */
const recoveredSale = ref(false)
const provider = ref<Provider>()
async function loadProvider() {
  try {
    provider.value = (await props.storage?.terminal?.config())?.provider
  } catch {
    provider.value = undefined
  }
}
onMounted(loadProvider)
watch(modal, (_, old) => { if (old === 'terminal') void loadProvider() })
const terminalState = shallowRef<TerminalState>()
async function readTerminal(request: SaleRequest) {
  const api = props.storage?.terminal
  if (!api || !request.payments.some(p => p.method === 'card')) return
  const state = await api.charge(request.requestId, 'status')
  if (state.provider === 'manual' && state.status === 'manual') return
  if (!state.provider || !state.status || state.provider === 'manual') throw new Error('Unklarer Terminalstatus.')
  return state
}
function approveTerminal() {
  const order = reservation.value
  if (!terminalState.value || !order || phase.value !== 'editing') return
  cardConfirmed.value = true
  if (!order.payments.some(p => p.method === 'cash')) settle()
}
const cardConfirmed = ref(false)
const hasMore = ref(false)
const cursors = ref<number[]>([])
const tapGuard = ref<'dialog' | 'sale' | null>(null)
let shieldTimer: ReturnType<typeof setTimeout>
onUnmounted(() => clearTimeout(shieldTimer))
// Nach einem Dialogwechsel darf der zweite Kontakt nicht die nächste Aktion auslösen.
function guardTransition(kind: 'dialog' | 'sale' = 'dialog') {
  tapGuard.value = kind
  clearTimeout(shieldTimer)
  shieldTimer = setTimeout(() => { tapGuard.value = null }, 450)
}
/**
 * Tastaturbedienung: Enter/Leertaste lösen Schaltflächen aus, ohne den
 * Berührungsschutz zu treffen. Während eines Dialogwechsels und bei gehaltener
 * Taste (Autorepeat) wird die Aktivierung deshalb verworfen.
 */
function keyGuard(event: KeyboardEvent) {
  // Nach einem Timeout kann der Fokus vom deaktivierten Knopf auf body
  // wechseln. Auch dann muss Escape die Geräteansicht erreichen.
  if (event.key === 'Escape' && event.type === 'keydown' && modal.value === 'devices') {
    event.preventDefault()
    event.stopPropagation()
    if (!event.repeat) closeDevices()
    return
  }
  if (event.key !== 'Enter' && event.key !== ' ') return
  if (!tapGuard.value && !(event.type === 'keydown' && event.repeat)) return
  event.preventDefault()
  event.stopPropagation()
}
onMounted(() => {
  window.addEventListener('keydown', keyGuard, true)
  window.addEventListener('keyup', keyGuard, true)
})
onUnmounted(() => {
  window.removeEventListener('keydown', keyGuard, true)
  window.removeEventListener('keyup', keyGuard, true)
})
let active: SaleRequest | undefined
let unresolvedPark: ParkedOrder | undefined
let releasing = false
let paymentSubmitted = false
let previousId: string | null = null
let parkId: string | undefined
const changedSincePark = ref(false)

/** Antwort liegt vor, passt aber nicht zur gesendeten Zahlung: Status unklar. */
class ConfirmationMismatch extends Error {}

function detail(problem: unknown): string {
  if (typeof problem === 'string') return problem
  return problem instanceof Error ? problem.message : 'Bitte prüfen Sie den lokalen Speicher.'
}

function reset() {
  bookingFiscal.value = null
  lastReceipt.value = undefined
  drawerAvailable.value = false
  drawerNotice.value = ''
  draft.value = createOrderDraft([])
  parked.value = undefined
  reservation.value = undefined
  active = undefined
  paymentSubmitted = false
  parkId = undefined
  changedSincePark.value = false
  confirmClear.value = false
  recoveredSale.value = false
  success.value = error.value = ''
}

/** „Leeren“ verwirft ungespeicherte Änderungen einer Parkbestellung erst beim zweiten Tippen. */
const confirmClear = ref(false)
function clearOrder() {
  if (locked.value) return
  if (parked.value && changedSincePark.value && !confirmClear.value) {
    confirmClear.value = true
    return
  }
  reset()
}

function closeDialog() {
  if (deviceBusy.value) return
  if (modal.value === 'setup') setup.mark('seen')
  if (returnToGuide && modal.value) {
    openTool('setup')
    return
  }
  if (modal.value && tapGuard.value !== 'sale') guardTransition()
  modal.value = null
  error.value = ''
}

function edit(change: () => SaleLine[], options?: OrderOptionsValue) {
  if (phase.value !== 'editing' || busy.value || reservation.value || tapGuard.value === 'sale') return
  try {
    const lines = change()
    if (!lines.length && !parked.value) reset()
    else if (parked.value && !options && draft.value.discountCents > 0) {
      // Nur bei Positionsänderungen darf der bereits geprüfte Parkrabatt
      // vorübergehend zu hoch sein. Neue Rabatte bleiben streng geprüft.
      const base = createOrderDraft(lines, draft.value.note)
      draft.value = { ...base, discountCents: draft.value.discountCents }
    } else {
      const { note, discountCents } = options ?? draft.value
      draft.value = createOrderDraft(lines, note, discountCents)
    }
    changedSincePark.value = !!lines.length || !!parked.value
    confirmClear.value = false
    active = undefined
    success.value = ''
    closeDialog()
  } catch (problem) {
    error.value = detail(problem)
  }
}

function matchesParkedLine(line: SaleLine, original: SaleLine) {
  return line.bundleId === original.bundleId && line.bundleInstance === original.bundleInstance && line.bundleName === original.bundleName
    && line.productId === original.productId && line.name === original.name
    && line.unitPriceCents === original.unitPriceCents && line.vatRate === original.vatRate
    && line.quantity <= original.quantity && line.extras.length === original.extras.length
    && line.extras.every((extra, i) => {
      const stored = original.extras[i]
      return stored && extra.id === stored.id && extra.name === stored.name && extra.priceCents === stored.priceCents
    })
}

const blockedProductIds = computed(() => draft.value.lines.filter(line => {
  const original = parked.value?.lines.find(item => item.lineId === line.lineId)
  return !original || !matchesParkedLine(line, original)
}).map(line => line.productId))

const uncertainCatalog = shallowRef<Catalog>()
function acceptCatalog(saved: Catalog, expected: Catalog) {
  catalog.value = saved
  closeDialog()
  if (JSON.stringify(saved) !== JSON.stringify(expected)) {
    throw new Error('Sortiment wurde zwischenzeitlich geändert. Gespeicherten Stand geladen. Bitte prüfen.')
  }
  setup.mark('catalog')
  success.value = 'Sortiment und Kassentasten gespeichert.'
  void checkBackup()
}

// Der Editor bleibt bis zum erfolgreichen Rücklesen mit seinem Entwurf geöffnet.
async function reconcileCatalog(read: () => Promise<Catalog>, expected: Catalog, problem?: unknown) {
  uncertainCatalog.value = expected
  let stored: Catalog
  try {
    stored = normalizeCatalog(await bounded(read()), true)
  } catch {
    throw new Error('Speicherstatus ungeklärt. Entwurf bleibt erhalten. Bitte Speicher prüfen.')
  }
  uncertainCatalog.value = undefined
  if (stored.revision === expected.revision - 1) {
    throw problem ?? new Error('Änderungen nicht gespeichert. Bitte erneut speichern.')
  }
  acceptCatalog(stored, expected)
}

function retryCatalog() {
  const expected = uncertainCatalog.value
  if (!expected) return
  void run(async store => {
    if (store.getCatalog) await reconcileCatalog(store.getCatalog, expected)
  })
}

function saveCatalog(next: Catalog) {
  void run(async store => {
    if (!store.saveCatalog || !store.getCatalog) throw new Error('Sortiment kann nicht gespeichert werden.')
    const updated = new Map(next.products.map(p => [p.productId, p]))
    for (const line of draft.value.lines) {
      if (line.bundleId ? matchesBundle(draft.value.lines, next.bundles, line) : matchesProduct(line, updated.get(line.productId))) continue
      const original = parked.value?.lines.find(l => l.lineId === line.lineId)
      if (!original || !matchesParkedLine(line, original)) {
        throw new Error('„' + line.name + '“ ist in der offenen Bestellung. Bitte zuerst parken oder kassieren.')
      }
    }
    const expected = normalizeCatalog({ ...next, revision: next.revision + 1 })
    let saved: Catalog
    try {
      saved = normalizeCatalog(await bounded(store.saveCatalog(next)))
    } catch (problem) {
      return reconcileCatalog(store.getCatalog, expected, problem)
    }
    acceptCatalog(saved, expected)
  })
}

function openEditor(id: string) {
  selectedLine.value = draft.value.lines.find(line => line.lineId === id)
  error.value = ''
  modal.value = 'line'
}

function updateLine(update: LineUpdate) {
  edit(() => draft.value.lines.map(line => {
    if (line.lineId !== update.lineId) return line
    const product = selectedProduct.value
    if (!product || line.bundleId) return { ...line, note: update.note }
    return { ...line, ...update, vatRate: rateForSelection(product, update.extras) }
  }))
}

async function run(action: (store: RegisterStorage) => Promise<void>) {
  if (busy.value) return
  busy.value = true
  bookingFiscal.value = null
  lastReceipt.value = undefined
  drawerAvailable.value = false
  drawerNotice.value = ''
  success.value = error.value = ''
  try {
    if (!props.storage) throw new Error('Bitte öffnen Sie die Desktop-App für den lokalen Speicher.')
    await action(props.storage)
  } catch (problem) {
    error.value = detail(problem)
  } finally {
    busy.value = false
  }
}

function showParked() {
  void run(async store => {
    orders.value = await store.listParked()
    for (const order of orders.value) calculateOrderSummary(order)
    modal.value = 'park'
  })
}

async function persistDraft(store: RegisterStorage, name: string) {
  parkId ??= createRequestId()
  const order = createParkedOrder(draft.value, parkId, name)
  unresolvedPark = order
  try {
    const saved = await store.park(order)
    if (!sameOrder(saved, order)) throw new Error('Abweichende Parkbestätigung.')
    parked.value = saved
    unresolvedPark = undefined
    changedSincePark.value = false
  } catch (problem) {
    // Bis zur Rückleseprüfung bleibt auch eine neu erzeugte Park-ID gebunden.
    modal.value = null
    phase.value = 'blocked'
    throw problem
  }
}

function park(name: string) {
  if (orderBlocked.value) return
  void run(async store => {
    await persistDraft(store, name)
    reset()
    closeDialog()
    success.value = '„' + name + '“ wurde geparkt.'
  })
}

function resume(order: ParkedOrder) {
  draft.value = createOrderDraft(order.lines, order.note, order.discountCents)
  parked.value = order
  changedSincePark.value = false
  confirmClear.value = false
  parkId = order.id
  active = undefined
  closeDialog()
}

function sameOrder(saved: ParkedOrder, expected: ParkedOrder) {
  return saved.id === expected.id && saved.name === expected.name
    && JSON.stringify(createOrderDraft(saved.lines, saved.note, saved.discountCents))
      === JSON.stringify(createOrderDraft(expected.lines, expected.note, expected.discountCents))
}

async function reconcilePark() {
  if (!unresolvedPark || !props.storage) return
  const expected = unresolvedPark
  const found = (await props.storage.listParked()).find(o => o.id === expected.id)
  if (found) {
    if (!sameOrder(found, expected) && (!parked.value || !sameOrder(found, parked.value))) {
      throw new Error('Gespeicherte Bestellung weicht ab. Bitte Speicher prüfen.')
    }
    parked.value = found
    changedSincePark.value = !sameOrder(found, expected)
  } else if (parked.value) throw new Error('Die gespeicherte Bestellung fehlt.')
  unresolvedPark = undefined
  error.value = found && !changedSincePark.value
    ? 'Parkbestellung gespeichert und wieder geöffnet.'
    : 'Änderungen nicht gespeichert. Bitte erneut parken.'
  phase.value = 'editing'
}

function discard(id: string) {
  if (parked.value?.id === id && changedSincePark.value) return
  void run(async store => {
    await store.discard(id)
    guardTransition()
    orders.value = orders.value.filter(o => o.id !== id)
    if (parked.value?.id === id) {
      reset()
      closeDialog()
    }
  })
}

async function loadPage(store: RegisterStorage, ids: number[], query = historyQuery.value) {
  const page = store.searchSales
    ? await store.searchSales(query, ids.at(-1))
    : await store.listSales(ids.at(-1))
  historyQuery.value = query
  sales.value = historyEntries(page.sales)
  hasMore.value = page.hasMore
  cursors.value = ids
  modal.value = 'history'
}

function showHistory(ids: number[] = [], query = historyQuery.value) {
  void run(store => loadPage(store, ids, query))
}

type Printable = SaleRecord & { business: ReceiptBusiness }
const printNotice = ref('')
const printing = ref(0)
let printQueue = Promise.resolve()

async function directPrint(sale: Printable, mode: ReceiptMode) {
  const devices = props.storage?.devices
  if (settings.value.receiptPrint !== 'direct' || !devices?.printReceipt) return false
  const sent = await sendPrint(() => devices.printReceipt!(sale.saleId, mode, receiptRows(sale, mode)))
  if (sent && mode === 'original' && lastReceipt.value?.saleId === sale.saleId) lastReceipt.value.mode = 'copy'
  return sent
}

async function printReport(rows: import('./receipts/receipt').PrintRow[]) {
  const send = props.storage?.devices?.printReport
  return settings.value.receiptPrint === 'direct' && send ? sendPrint(() => send(rows)) : false
}

async function sendPrint(send: () => Promise<boolean>) {
  const devices = props.storage?.devices
  if (!devices) return false
  if (setup.queue.value) throw new Error('Zuerst die Windows-Warteschlange unter Geräte prüfen.')
  try {
    return await withTimeout(send(), DEVICE_TIMEOUTS.print, 'Druckergebnis unklar. Warteschlange prüfen.')
  } catch (problem) {
    if (isQueueUnclear(problem)) {
      setup.confirmed.value = false
      setup.mark('queue', 'print')
      if (setup.config.value) void devices.setDeviceTested(setup.config.value, false).catch(() => undefined)
    }
    throw new Error(deviceErrorText(problem) || 'Druck fehlgeschlagen. Bitte Gerät prüfen.', { cause: problem })
  }
}

// Nur nach einer neuen Bestätigung. Der nächste Verkauf wartet nie auf den Druck.
function printAfterBooking(saleId: number) {
  const get = props.storage?.getReceipt
  if (!get || settings.value.receiptPrint !== 'direct' || !props.storage?.devices?.printReceipt) return
  const rules = { ...settings.value }
  printing.value++
  printQueue = printQueue.then(async () => {
    const sale = await bounded(get(saleId))
    if (sale.saleId !== saleId) throw new Error('Falscher Beleg geladen.')
    for (const mode of automaticJobs(rules, sale)) {
      if (!await directPrint(sale, mode)) break
    }
  }).catch(problem => {
    printNotice.value = 'Druck für Nr. ' + saleId + ' prüfen. ' + detail(problem)
  }).finally(() => { printing.value-- })
}

async function showReceipt({ saleId, mode }: { saleId: number, mode: ReceiptMode }) {
  if (busy.value || !props.storage?.getReceipt) return
  busy.value = true
  error.value = ''
  try {
    const sale = await bounded(props.storage.getReceipt(saleId))
    if (sale.saleId !== saleId || !sale.business) throw new Error('Der geladene Beleg stimmt nicht überein.')
    if (await directPrint(sale, mode)) {
      printNotice.value = 'Druckauftrag gesendet. Ausdruck prüfen.'
      return
    }
    preview.value = { sale, mode }
  } catch (problem) {
    error.value = detail(problem)
  } finally {
    busy.value = false
  }
}

function closeReceipt() {
  preview.value = undefined
  guardTransition()
}

function markPrinted() {
  if (lastReceipt.value && preview.value?.sale.saleId === lastReceipt.value.saleId) {
    lastReceipt.value.mode = 'copy'
    preview.value = { ...preview.value, mode: 'copy' }
  }
}

function nextPage() {
  const last = sales.value.at(-1)
  if (hasMore.value && last) showHistory([...cursors.value, last.saleId])
}

function checkRefund(id: number) {
  void run(async store => {
    if (!store.terminal) return
    const state = await store.terminal.refund(id, 'status')
    if (state.status === 'succeeded') await store.terminal.refund(id, 'refund')
    else if (['refunding', 'refunded', 'unknown'].includes(state.status)) await store.terminal.refund(id, 'pollRefund')
    await loadPage(store, cursors.value)
  })
}

function refund(id: number) {
  void run(async store => {
    await store.confirmRefund(id)
    await loadPage(store, cursors.value)
  })
}

const reversals = new Map<number, { id: string, reason: string, uncertain: boolean }>()
function reverse(payload: StornoPayload) {
  if (staff.required.value) return
  if (staff.operator.value) payload = { ...payload, employeeId: staff.operator.value.id }
  void run(async store => {
    const original = sales.value.find(sale => sale.saleId === payload.saleId)
    if (!original || original.reversed) throw new Error('Verkauf nicht verfügbar.')
    if (store.operations && !shiftOpen.value) throw new Error('Bitte vor dem Storno unter „Schicht“ eine Schicht eröffnen.')
    const attempt = reversals.get(payload.saleId) ?? { id: createRequestId(), reason: payload.reason, uncertain: false }
    if (attempt.reason !== payload.reason) throw new Error('Bitte prüfen Sie zuerst den Verlauf und den ursprünglichen Stornogrund.')
    reversals.set(payload.saleId, attempt)
    const book = async () => {
      const result = await store.reverse(attempt.id, payload)
      if (result.requestId !== attempt.id || !Number.isSafeInteger(result.saleId) || result.saleId <= 0
        || result.totalCents !== -original.totalCents || result.changeCents !== -(original.changeCents ?? 0)) {
        throw new Error('Stornobestätigung stimmt nicht mit dem Verkauf überein.')
      }
      return result
    }
    // Bei verlorener Antwort denselben idempotenten Auftrag abgleichen.
    const rejectedReason = (problem: unknown) => /^Stornogrund (enthält ungültige Zeichen|muss sichtbaren Text enthalten|darf höchstens )/.test(detail(problem))
    const result = await book().catch(problem => {
      // Nur eine eindeutige fachliche Ablehnung des ersten Versuchs gibt die ID frei.
      if (rejectedReason(problem) && !attempt.uncertain) {
        reversals.delete(payload.saleId)
        throw problem
      }
      attempt.uncertain = true
      return book()
    })
    reversals.delete(payload.saleId)
    closeDialog()
    void afterBooking()
    lastReceipt.value = { saleId: result.saleId, mode: 'original', kitchen: false }
    printAfterBooking(result.saleId)
    drawerNotice.value = ''
    drawerAvailable.value = original.payments.some(p => p.method === 'cash')
    success.value = 'Verkauf Nr. ' + payload.saleId + ' storniert · Gegenbuchung Nr. ' + result.saleId
    if (original.payments.some(p => p.method === 'card')) {
      if (automaticRefund(original.terminal) && store.terminal) {
        const booked = success.value
        success.value = booked + ' · Kartenerstattung wird angefordert …'
        try {
          const refund = await store.terminal.refund(result.saleId, 'refund')
          success.value = booked + (refund.status === 'refunded' ? ' · Karte erstattet.' : ' · Kartenerstattung im Verlauf prüfen.')
        } catch {
          success.value = booked + ' · Kartenerstattung unklar. Im Verlauf prüfen. Nicht doppelt erstatten.'
        }
      } else {
        success.value += ' · Kartenerstattung offen. Bitte im Verlauf bestätigen.'
      }
    }
  })
}

function confirmSale(request: SaleRequest, result: SaleResult, recovered: boolean, reversal?: number | null) {
  const validId = Number.isSafeInteger(result.saleId) && result.saleId > 0
  const expected = validId ? createSaleResult(request, result.saleId) : undefined
  if (!expected || result.requestId !== request.requestId
    || result.totalCents !== expected.totalCents || result.changeCents !== expected.changeCents) {
    throw new ConfirmationMismatch('Die Bestätigung stimmt nicht mit der aktuellen Zahlung überein.')
  }
  if (!recovered) guardTransition('sale')
  previousId = request.requestId
  reset()
  closeDialog()
  const tip = request.payments.find(p => p.method === 'cash')?.tipCents
  const change = result.changeCents ? ' · Rückgeld ' + formatEuro(result.changeCents) : ''
  const methods = request.payments.map(p => p.method === 'cash' ? 'Bar' : 'Karte').join(' + ')
  success.value = reversal
    ? 'Verkauf Nr. ' + result.saleId + ' wurde bereits storniert (Nr. ' + reversal + ').'
    : 'Verkauf Nr. ' + result.saleId + ' · ' + formatEuro(result.totalCents) + ' · ' + methods + change + (tip ? ' · Trinkgeld ' + formatEuro(tip) : '')
  if (reversal && request.payments.some(p => p.method === 'card')) {
    success.value += ' Status der Kartenerstattung im Verlauf prüfen.'
  }
  lastReceipt.value = { saleId: result.saleId, mode: recovered ? 'copy' : 'original', kitchen: !reversal }
  drawerNotice.value = ''
  drawerAvailable.value = !recovered && request.payments.some(p => p.method === 'cash')
  if (!recovered) printAfterBooking(result.saleId)
  recoveredSale.value = recovered
  phase.value = recovered ? 'confirmed' : 'editing'
  void afterBooking()
}

function describePayments(request: SaleRequest): string {
  return request.payments.map(p =>
    (p.method === 'cash' ? 'Bar ' : 'Karte ') + formatEuro(p.amountCents) + (p.tipCents ? ' + Trinkgeld ' + formatEuro(p.tipCents) : ''),
  ).join(' + ')
}

function pending(request: SaleRequest, message: string) {
  active = request
  draft.value = createOrderDraft(request.lines, request.note, request.discountCents)
  error.value = message + ' ' + describePayments(request) + '. Bitte keine erneute Zahlung anfordern.'
  phase.value = 'pending'
}

/** Beim Sperren gehaltene Anfrage, damit die Abgleichsanzeige Bestellung und Zahlung zeigt. */
const heldRequest = shallowRef<SaleRequest>()
watch(phase, next => { heldRequest.value = next === 'blocked' ? active : undefined })
const heldSummary = computed(() => heldRequest.value && calculateOrderSummary(heldRequest.value))

/**
 * Bestellung, die eine externe Sicherung nicht enthält: ein ungeparkter
 * Entwurf oder ungespeicherte Änderungen an einer geparkten Bestellung.
 * Unverändert gespeicherte Parkbestellungen sind enthalten und lösen keine Warnung aus.
 */
const openDraft = computed<OpenDraft | null>(() => {
  if (parked.value) {
    return changedSincePark.value
      ? { state: 'unsaved', name: parked.value.name, itemCount: summary.value.itemCount, totalCents: orderBlocked.value ? null : summary.value.totalCents }
      : null
  }
  return draft.value.lines.length && summary.value.totalCents !== null
    ? { state: 'unparked', name: null, itemCount: summary.value.itemCount, totalCents: summary.value.totalCents }
    : null
})

/** Bedienhilfe passend zum wiederhergestellten Zustand. */
const recoveryHelp = computed(() => {
  if (phase.value === 'confirmed' && recoveredSale.value) {
    return 'Dieser Verkauf wurde bereits gebucht. Nicht erneut kassieren. '
      + 'Hat der Gast keinen Beleg, „Kopie“ drucken. Danach „Neue Bestellung“ tippen.'
  }
  if (phase.value === 'pending') {
    return 'Die Zahlung ist bereits erfasst. „Verkauf fortsetzen“ bucht genau diese Zahlung ohne neue Belastung. '
      + 'Die Bestellung bleibt bis zur Bestätigung gesperrt.'
  }
  return ''
})

/**
 * Parkbestellung einer gesicherten Zahlung. Sie muss vorhanden und
 * unverändert sein; eine fehlende oder abweichende Bestellung unter
 * derselben ID bleibt geschützt und sperrt den Abschluss.
 */
async function paidParkedOrder(request: SaleRequest): Promise<ParkedOrder | undefined> {
  if (!request.parkedOrderId || !props.storage) return undefined
  const order = (await props.storage.listParked()).find(o => o.id === request.parkedOrderId)
  if (!order) throw new Error('Zugehörige Parkbestellung fehlt.')
  const paid = { id: order.id, name: order.name, lines: request.lines, note: request.note, discountCents: request.discountCents }
  if (!sameOrder(order, paid)) throw new Error('Parkbestellung weicht von der gesicherten Zahlung ab. Bitte Speicher prüfen.')
  return order
}

let recoverToken = 0
async function recover() {
  // Nur die jüngste Prüfung darf den Zustand setzen (verzögerte Antworten verwerfen).
  const token = ++recoverToken
  phase.value = 'checking'
  error.value = ''
  try {
    const current = props.recoverCheckout ? await props.recoverCheckout() : null
    if (props.storage?.getCatalog) catalog.value = normalizeCatalog(await bounded(props.storage.getCatalog()), true)
    if (props.storage?.operations) shiftOpen.value = !!(await props.storage.operations.getShift())
    if (staff.api) await bounded(staff.load())
    if (props.storage?.operations?.settings) settings.value = await bounded(props.storage.operations.settings.get())
    if (props.storage?.operations?.fiscal) await updateFiscal()
    if (token !== recoverToken) return
    void checkBackup()
    if (unresolvedPark) {
      await reconcilePark()
      return
    }
    if (!props.recoverCheckout) {
      phase.value = 'editing'
      return
    }
    if (!active && draft.value.lines.length) {
      // Nach einem Lesefehler im Sortiment gehört die letzte Bestätigung
      // noch zum vorherigen Verkauf. Den offenen Entwurf nicht ersetzen.
      if ((current && !current.result) || (current?.result?.requestId ?? null) !== previousId) {
        throw new Error('Buchungsstatus hat sich geändert. Offene Bestellung bleibt erhalten.')
      }
      phase.value = 'editing'
      return
    }
    if (current?.reserved) {
      if (current.result) throw new Error('Zahlung ist zugleich reserviert und bestätigt. Bitte Speicher prüfen.')
      const raw = current.request
      const request = createSaleRequest(raw, raw.requestId, raw.payments.map(p => ({ ...p, confirmed: true })), raw.parkedOrderId ?? undefined, raw.employeeId)
      if (active && JSON.stringify(active) !== JSON.stringify(request)) throw new Error('Abweichende Reservierung.')
      const order = await paidParkedOrder(request)
      const terminal = await readTerminal(request)
      if (token !== recoverToken) return
      terminalState.value = terminal
      if (order) resume(order)
      active = request
      draft.value = createOrderDraft(request.lines, request.note, request.discountCents)
      showReservation(request, true, !terminal && !!current.cardConfirmed)
      return
    }
    if (releasing) {
      previousId = current?.request.requestId ?? null
      return finishRelease()
    }
    if (reservation.value && !current) throw new Error('Gesicherte Zahlung fehlt. Bitte Speicher prüfen.')
    if (!reservation.value && active && current?.result && current.request.requestId === previousId) {
      // Wurde die Zahlung bereits zur Buchung gesendet, bleibt genau diese Anfrage gebunden.
      if (paymentSubmitted) {
        pending(active, 'Buchung noch nicht bestätigt.')
        return
      }
      active = undefined
      phase.value = 'editing'
      return
    }
    if (!current) {
      if (token === 1 && setup.showWelcome && !shiftOpen.value && !commissioned.value && !fiscalBlocked.value) {
        modal.value = 'setup'
      }
      previousId = null
      active = undefined
      phase.value = 'editing'
      return
    }
    const raw = current.request
    // Beide Seiten mit gleicher Feldreihenfolge und ohne optionale Nullwerte vergleichen.
    const request = createSaleRequest(raw, raw.requestId, raw.payments, raw.parkedOrderId ?? undefined, raw.employeeId)
    if (active && JSON.stringify(request) !== JSON.stringify(active)) {
      if (!current.result || request.requestId === active.requestId || current.result.requestId !== request.requestId) {
        throw new Error('Abweichender offener Vorgang. Die aktuelle Bestellung bleibt erhalten. Bitte Speicher prüfen.')
      }
      if (!paymentSubmitted) {
        throw new Error('Die letzte Bestätigung gehört zu einer anderen Bestellung. Bitte Speicher prüfen.')
      }
      previousId = request.requestId
      pending(active, 'Die letzte Bestätigung gehört zu einem anderen Verkauf. Aktuelle Buchung fortsetzen.')
      return
    }
    if (current.result) confirmSale(request, current.result, true, current.reversedBySaleId)
    else {
      // Bereits vorbereitete Zahlung: ohne neue Reservierung mit derselben
      // ID fortsetzen und die zugehörige Parkbestellung anzeigen.
      const order = await paidParkedOrder(request)
      if (token !== recoverToken) return
      reservation.value = undefined
      parked.value = order
      changedSincePark.value = false
      parkId = order?.id
      pending(request, 'Buchung noch offen.')
    }
  } catch (problem) {
    if (token !== recoverToken) return
    error.value = detail(problem)
    phase.value = 'blocked'
  }
}

async function save(request: SaleRequest) {
  active = request
  paymentSubmitted = true
  phase.value = 'saving'
  error.value = success.value = ''
  try {
    const result = await props.saveSale(request, previousId)
    confirmSale(request, result, false)
  } catch (problem) {
    modal.value = null
    if (props.recoverCheckout) {
      error.value = detail(problem)
      phase.value = 'blocked'
    } else if (problem instanceof ConfirmationMismatch) {
      // Antwort ohne Journalabgleich unklar: Anfrage und ID halten, keine neue Zahlung.
      reservation.value = undefined
      pending(request, 'Bestätigung passt nicht zur Zahlung. Buchungsstatus unklar.')
    } else {
      error.value = detail(problem)
      phase.value = 'editing'
      reservation.value = undefined
    }
  }
}

function showReservation(request: SaleRequest, restored: boolean, confirmed: boolean) {
  reservation.value = request
  paymentSubmitted = false
  releasing = false
  cardConfirmed.value = confirmed
  recovered.value = restored
  phase.value = 'editing'
  modal.value = 'settlement'
}

function journal(action: (store: RegisterStorage) => Promise<void>) {
  void run(async store => {
    try {
      await action(store)
    } catch (problem) {
      modal.value = null
      phase.value = 'blocked'
      throw problem
    }
  })
}

function reserve(payments: Payment[], cardMode?: CardMode) {
  if (phase.value !== 'editing' || busy.value || unresolvedPark || modal.value !== 'payment' || preview.value || orderBlocked.value) return
  journal(async store => {
    const request = createSaleRequest(draft.value, active?.requestId ?? createRequestId(),
      payments.map(p => ({ ...p, confirmed: true })), parked.value?.id, staff.operator.value?.id)
    active = request
    paymentSubmitted = false
    const id = await store.reserve({ ...request, payments }, previousId, ...(cardMode ? [cardMode] as const : []))
    if (id !== request.requestId) throw new Error('Abweichende Zahlungsreservierung.')
    terminalState.value = await readTerminal(request)
    showReservation(request, false, false)
    guardTransition()
  })
}

function finishRelease() {
  releasing = false
  active = undefined
  reservation.value = undefined
  phase.value = 'editing'
  closeDialog()
  success.value = 'Zahlung aufgehoben. Bestellung wieder bearbeitbar.'
}

function release() {
  const order = reservation.value
  if (!order || preview.value) return
  journal(async store => {
    releasing = true
    previousId = await store.release(order.requestId)
    finishRelease()
  })
}

function confirmCard() {
  const order = reservation.value
  if (!order || preview.value) return
  journal(async store => {
    await store.confirmCard(order.requestId)
    cardConfirmed.value = true
  })
}

function settle() {
  const order = reservation.value
  if (!order || busy.value || phase.value !== 'editing' || preview.value) return
  if (!cardConfirmed.value && order.payments.some(p => p.method === 'card')) return
  void save(order)
}

function payment(direct?: CardMode) {
  modal.value = 'payment'
  const total = summary.value.totalCents
  if (direct && total) reserve([{ method: 'card', amountCents: total, tenderedCents: total, confirmed: false }], direct)
}

function checkout(direct?: CardMode) {
  // Aus der Druckansicht heraus wird nie gebucht.
  if (preview.value || busy.value) return
  if (phase.value === 'confirmed') {
    guardTransition()
    phase.value = 'editing'
    recoveredSale.value = false
    success.value = ''
  } else if (phase.value === 'pending' && active) {
    void save(active)
  } else if (!locked.value) {
    error.value = ''
    if (staff.required.value) {
      error.value = 'Bitte oben einen Bediener wählen.'
      return
    }
    if (fiscalBlocked.value) {
      error.value = hint.value
      modal.value = 'operations'
      return
    }
    if (props.storage?.operations && !shiftOpen.value) {
      modal.value = 'operations'
      return
    }
    if (orderBlocked.value) return
    const order = parked.value
    if (order && changedSincePark.value) {
      // Änderungen sichern, bevor eine externe Zahlung angefordert wird.
      void run(async store => {
        await persistDraft(store, order.name)
      }).then(() => {
        if (!error.value && !changedSincePark.value && !locked.value) payment(direct)
      })
    } else payment(direct)
  }
}
</script>

<template>
  <TouchInputHost :mode="settings.keyboard" />
  <div class="register-screen" :inert="!!preview" :aria-busy="busy || phase === 'saving' || phase === 'checking'">
    <div v-if="tapGuard" class="tap-shield" aria-hidden="true" />
    <div v-if="modal === 'setup'" class="setup-layer" @keydown.esc="closeDialog">
      <SetupGuide :demo="demoConfirmed" :completed="setup.completed.value" @navigate="navigateSetup" @dismiss="closeDialog" />
    </div>
    <TerminalSettings v-if="modal === 'terminal' && storage?.terminal" :api="storage.terminal" @close="closeDialog" />
    <div v-if="modal === 'devices' && storage?.devices" class="setup-layer devices-layer" role="dialog" aria-modal="true"
      aria-labelledby="devices-title">
      <header>
        <h2>Geräte</h2>
        <p v-if="warnOnClose" role="alert">Gerätetest nicht abgeschlossen. Die Lade bleibt im Verkauf gesperrt.</p>
        <button type="button" class="options" :disabled="deviceBusy" @click="closeDevices">
          {{ warnOnClose ? 'Trotzdem schließen' : returnToGuide ? 'Zur Ersteinrichtung' : 'Schließen' }}
        </button>
      </header>
      <div class="device-scroll">
        <DevicesPanel :storage="storage.devices" :blocked-job="setup.queue.value" @queue="setup.mark('queue', $event)"
          @busy="deviceBusy = $event; warnOnClose = false" @saved="setup.selectDevice" @pending="devicePending = $event; warnOnClose = false"
          @reset="setup.confirmed.value = false" @tested="setup.confirmed.value = true" />
      </div>
    </div>
    <header class="topbar" :class="{ staffed: staff.people.value.length || (setup.tested.value && setup.config.value?.drawerEnabled) }" :inert="!!modal">
      <OperatorSwitch :disabled="locked" />
      <img src="/stand.svg" width="40" height="40" alt="">
      <h1>Imbuss</h1>
      <span class="mode-badge" :class="{ active: mode === 'RKSV aktiv', failure: mode === 'Signaturausfall' || mode === 'Karten-PIN fehlt' }" aria-live="polite">{{ mode }}</span>
      <button v-if="storage?.operations" class="nav-button operations" :disabled="locked" @click="error = ''; modal = 'operations'">
        <Store :size="19" /> Schicht<span class="shift-dot" :class="{ opened: shiftOpen }" :aria-label="shiftOpen ? 'offen' : 'geschlossen'" />
      </button>
      <button class="nav-button catalog" :disabled="locked || !staff.manager.value" @click="error = ''; modal = 'catalog'">
        <LayoutGrid :size="19" /> Sortiment
      </button>
      <button class="nav-button park" :disabled="locked" @click="showParked"><PauseCircle :size="19" /> Parken & öffnen</button>
      <button v-if="setup.tested.value && setup.config.value?.drawerEnabled" type="button" class="nav-button manual-drawer"
        :disabled="locked || staff.required.value" @click="openDrawer(true)">Lade öffnen</button>
      <button class="nav-button history" :disabled="locked" @click="showHistory([], { number: '', date: '' })"><History :size="19" /> Verlauf</button>
      <time :datetime="new Date(currentTime).toISOString()">
        <Clock3 :size="18" /> <span>{{ calendar.format(currentTime) }}</span> <b>·</b> {{ clock.format(currentTime) }}
      </time>
    </header>

    <div v-if="printNotice" class="backup-warning" role="status" :inert="!!modal">
      {{ printNotice }} <button type="button" @click="printNotice = ''">Schließen</button>
    </div>
    <div v-if="backupWarning" class="backup-warning" role="alert" :inert="!!modal">
      {{ backupWarning }}
      <button :disabled="checkingBackup" @click="checkBackup">{{ checkingBackup ? 'Prüfung läuft …' : 'Sicherung prüfen' }}</button>
    </div>
    <section v-if="fiscalOutage" class="fiscal-alert" :class="{ overdue: outageOverdue }" role="alert" aria-labelledby="fiscal-alert-title" :inert="!!modal">
      <ShieldAlert :size="26" aria-hidden="true" />
      <div>
        <h2 id="fiscal-alert-title">Sicherheitseinrichtung ausgefallen</h2>
        <p>
          Seit {{ formatReceiptTime(fiscalOutage.since) }} · {{ fiscalOutage.unsignedReceipts }} {{ fiscalOutage.unsignedReceipts === 1 ? 'Beleg' : 'Belege' }} ohne Signatur.
          Wenn möglich auf die Ersatzkasse wechseln. Sonst tragen alle Belege den Hinweis „Sicherheitseinrichtung ausgefallen“.
        </p>
        <p class="fiscal-alert-report">
          {{ outageOverdue
            ? 'Ausfall dauert über 48 Stunden: jetzt ohne unnötigen Aufschub in FinanzOnline melden.'
            : 'Dauert der Ausfall über 48 Stunden, ist er in FinanzOnline zu melden.' }}
          Nach der Behebung unter Schicht → RKSV wiederherstellen (Sammelbeleg).
        </p>
      </div>
      <button type="button" class="fiscal-alert-open" :disabled="fiscalAlertLocked" @click="openFiscal">Ausfall &amp; Wiederherstellung</button>
    </section>
    <section v-else-if="pinMissing" class="fiscal-alert pin-alert" role="alert" aria-labelledby="pin-alert-title" :inert="!!modal">
      <KeyRound :size="26" aria-hidden="true" />
      <div>
        <h2 id="pin-alert-title">Karten-PIN fehlt</h2>
        <p>
          Vor der nächsten Zahlung bitte die PIN der Signaturkarte eingeben. Bestellungen bleiben erhalten.
        </p>
      </div>
      <button type="button" class="fiscal-alert-open open-card-pin" :disabled="fiscalAlertLocked" @click="openFiscal">Karten-PIN eingeben</button>
    </section>
    <div v-if="phase === 'checking'" class="storage-screen" role="status">Buchungsstatus wird geprüft …</div>
    <div v-else-if="phase === 'blocked'" class="storage-screen">
      <section class="blocked-card" role="alertdialog" aria-modal="true" aria-labelledby="problem" aria-describedby="hint">
        <div class="blocked-body">
          <h2 id="problem">{{ unresolvedPark ? 'Parkbestellung prüfen' : heldRequest ? 'Buchungsstatus ungeklärt' : 'Kasse nicht bereit' }}</h2>
          <p id="hint">{{ error }}</p>
          <template v-if="heldRequest && heldSummary">
            <dl class="held-order" aria-label="Erhaltene Bestellung">
              <div><dt>Bestellung</dt><dd>{{ heldRequest.lines.map(line => line.quantity + ' × ' + line.name).join(' · ') }}</dd></div>
              <div><dt>Gesamt</dt><dd class="held-total">{{ formatEuro(heldSummary.totalCents) }}</dd></div>
              <div><dt>Zahlung</dt><dd>{{ describePayments(heldRequest) }}</dd></div>
            </dl>
            <p class="held-intro">Die Bestellung bleibt erhalten. So gleichen Sie ab:</p>
            <ol class="held-steps">
              <li>Nicht erneut kassieren und keine neue Kartenzahlung starten.</li>
              <li v-if="heldRequest.payments.some(p => p.method === 'card')">Am Kartenterminal die letzte Transaktion prüfen.</li>
              <li v-if="heldRequest.payments.some(p => p.method === 'cash')">Erhaltenes Bargeld getrennt bereithalten.</li>
              <li>Desktop-App und Speicherplatz prüfen, dann „Erneut prüfen“ tippen.</li>
            </ol>
          </template>
        </div>
        <!-- Außerhalb des scrollbaren Inhalts: bleibt bei langen Bestellungen und Meldungen sichtbar. -->
        <button type="button" class="checkout-button retry" @click="recover">Erneut prüfen</button>
      </section>
    </div>

    <main v-else class="workspace" :inert="!!modal">
      <section class="order-panel" aria-labelledby="order-heading">
        <header class="order-head">
          <ReceiptText :size="23" />
          <h2 id="order-heading">{{ parked?.name ?? 'Bestellung' }}</h2>
          <span class="count" :aria-label="summary.itemCount + ' Artikel'">{{ summary.itemCount }}</span>
          <button type="button" class="clear-button" :class="{ confirming: confirmClear }"
            :disabled="locked || (!summary.itemCount && !parked)" @click="clearOrder">
            <Trash2 :size="17" /> {{ confirmClear ? 'Verwerfen' : 'Leeren' }}
          </button>
        </header>

        <OrderList
          :lines="draft.lines"
          :historical-ids="historicalIds"
          :extras-ids="extrasIds"
          :disabled="phase !== 'editing' || busy"
          @increment="id => edit(() => incrementLine(draft.lines, id))"
          @decrement="id => edit(() => incrementLine(draft.lines, id, -1))"
          @remove="id => edit(() => removeLine(draft.lines, id))"
          @edit="openEditor"
        />

        <footer class="checkout">
          <!-- Hinweise und Belegaktionen scrollen; Summe und Hauptaktion bleiben sichtbar. -->
          <div class="checkout-messages">
            <p v-if="confirmClear && parked" class="notice notice--warning clear-warning" role="alert">
              Änderungen an „{{ parked.name }}“ sind nicht gespeichert. „Verwerfen“ löscht diese Änderungen.
              <template v-if="!orderBlocked">Zum Speichern unter „Parken &amp; öffnen“ aktualisieren.</template>
            </p>
            <p v-if="parked && !summary.itemCount" class="notice notice--success">
              Ersatzartikel wählen. Notiz und Rabatt ({{ formatEuro(draft.discountCents) }}) bleiben erhalten.
              <template v-if="!confirmClear">„Leeren“ verlässt die Parkbestellung.</template>
            </p>
            <p v-if="discountWarning" class="notice notice--warning discount-warning" role="status">
              {{ discountWarning }}
            </p>
            <p v-if="success" class="notice sale-notice" :class="successClass" role="status">
              {{ success }}
              <strong v-if="bookingFiscal === 'checking'" class="sale-fiscal"> · RKSV-Status wird geprüft …</strong>
              <strong v-else-if="bookingFiscal === 'unsigned'" class="sale-fiscal"> · Beleg ohne Signatur – Sicherheitseinrichtung ausgefallen</strong>
              <strong v-else-if="bookingFiscal === 'unknown'" class="sale-fiscal"> · RKSV-Status nicht bestätigt. Bitte unter Schicht → RKSV prüfen.</strong>
            </p>
            <div v-if="success && lastReceipt && storage?.getReceipt" class="receipt-tools">
              <button type="button" class="options" :disabled="busy || !!modal || printing > 0" @click="showReceipt(lastReceipt)">
                <ReceiptText :size="18" /> {{ lastReceipt.mode === 'copy' ? 'Kopie' : 'Beleg' }}
              </button>
              <button v-if="lastReceipt.kitchen" type="button" class="options" :disabled="busy || !!modal || printing > 0"
                @click="showReceipt({ saleId: lastReceipt.saleId, mode: 'kitchen' })">
                <ChefHat :size="18" /> Küchenbon
              </button>
            </div>
            <button v-if="success && drawerAvailable && setup.tested.value && setup.config.value?.drawerEnabled"
              type="button" class="options open-drawer" :disabled="locked" @click="openDrawer()">Lade öffnen</button>
            <p v-if="success && drawerAvailable && setup.config.value?.drawerEnabled && !setup.tested.value" class="notice notice--warning">
              Lade gesperrt. Unter Schicht → Geräte {{ setup.queue.value ? 'Warteschlange und Gerät prüfen.' : 'Testbon und Lade bestätigen.' }}
            </p>
            <p v-if="drawerNotice" class="notice notice--info" role="status">{{ drawerNotice }}</p>
            <p v-if="error && !modal" class="notice notice--error" role="alert">{{ error }}</p>
            <p v-if="recoveryHelp" class="notice notice--info recovery-help">{{ recoveryHelp }}</p>
            <button v-if="summary.itemCount" class="options" :disabled="locked" @click="error = ''; modal = 'options'">
              <StickyNote :size="18" />
              <span>{{ draft.note || 'Notiz und Rabatt' }}</span>
              <strong v-if="draft.discountCents">−{{ formatEuro(draft.discountCents) }}</strong>
            </button>
          </div>
          <div class="total-row" aria-live="polite">
            <span>Gesamtsumme</span>
            <strong v-if="summary.totalCents === null" class="total-value total-value--open">Rabatt prüfen</strong>
            <strong v-else class="total-value">{{ formatEuro(summary.totalCents) }}</strong>
          </div>
          <div class="checkout-actions">
            <template v-if="provider && phase === 'editing' && (!storage?.operations || shiftOpen) && !fiscalBlocked && !orderBlocked">
              <button v-if="provider !== 'manual'" type="button" class="direct-card card-terminal" :disabled="locked"
                @click="checkout('terminal')">{{ providerLabels[provider] }}</button>
              <button type="button" class="direct-card card-manual" :disabled="locked" @click="checkout('manual')">
                {{ provider === 'manual' ? 'Karte' : 'Karte manuell' }}
              </button>
            </template>
            <button
              type="button"
              class="checkout-button"
              :disabled="busy || !!modal || phase === 'saving' || (orderBlocked && !pinMissing && phase !== 'confirmed' && (!storage?.operations || shiftOpen))"
              @click="checkout()"
            >
              <Wallet :size="26" />
              <span v-if="phase === 'confirmed'">Neue Bestellung</span>
              <span v-else-if="phase === 'pending'">Verkauf fortsetzen</span>
              <span v-else-if="closed">RKSV-Archiv öffnen</span>
              <span v-else-if="pinMissing && phase === 'editing'">Karten-PIN eingeben</span>
              <span v-else-if="phase === 'editing' && storage?.operations && !shiftOpen">Schicht eröffnen</span>
              <span v-else>{{ phase === 'saving' ? 'Wird gespeichert …' : 'Kassieren' }}</span>
            </button>
          </div>
          <p class="demo-hint">{{ hint }}</p>
        </footer>
      </section>

      <ProductGrid
        :products="gridProducts"
        :categories="catalog.categories"
        :disabled="closed || locked || tapGuard === 'sale'"
        @select="selectProduct"
      />
    </main>
    <div v-if="uncertainCatalog" class="catalog-recovery">
      <section role="alertdialog" aria-modal="true" aria-label="Sortiment prüfen">
        <p>{{ error || 'Gespeichertes Sortiment wird geprüft …' }}</p>
        <button class="checkout-button retry" :disabled="busy" @click="retryCatalog">Erneut prüfen</button>
      </section>
    </div>
    <CatalogManager v-if="modal === 'catalog'" :catalog="catalog" :busy="busy || !!uncertainCatalog"
      :inert="!!uncertainCatalog" :blocked-product-ids="blockedProductIds" :error="error"
      @save="saveCatalog" @cancel="closeDialog" />
    <OpenPrice v-if="modal === 'price' && openProduct" :product="openProduct" @close="closeDialog"
      @confirm="product => edit(() => addProduct(draft.lines, product, { lineId: createRequestId() }))" />
    <LineEditor v-if="modal === 'line' && selectedLine" :line="selectedLine" :available-extras="selectedLine.bundleId ? [] : selectedProduct?.extras"
      :historical="!selectedProduct" :product="selectedProduct"
      :error="error" @save="updateLine" @cancel="closeDialog" />
    <OrderOptions v-if="modal === 'options'" :note="draft.note" :discount-cents="draft.discountCents"
      :subtotal-cents="summary.subtotalCents" :error="error" @save="options => edit(() => draft.lines, options)" @cancel="closeDialog" />
    <ParkedOrders v-if="modal === 'park'" :draft="draft" :orders="orders" :current-name="parked?.name" :current-id="parked?.id" :modified="changedSincePark"
      :blocked-reason="discountWarning"
      :busy="busy" :error="error" @park="park" @resume="resume" @discard="discard" @close="closeDialog" />
    <PaymentDialog v-if="modal === 'payment' && summary.totalCents !== null" :total-cents="summary.totalCents" :vat-groups="summary.vatGroups"
      :currencies="settings.currencies" :api="storage?.terminal" :busy="busy" :error="error" @reserve="reserve" @cancel="closeDialog" />
    <SettlementDialog v-if="modal === 'settlement' && reservation" :request="reservation" :recovered="recovered"
      :busy="busy || phase === 'saving'" :card-confirmed="cardConfirmed"
      :api="storage?.terminal" :terminal="terminalState" @approved="approveTerminal"
      @card="confirmCard" @release="release" @settle="settle" />
    <OperationsDialog v-if="modal === 'operations' && storage?.operations" :storage="storage.operations" :print-report="printReport" :get-receipt="storage.getReceipt" :direct-copy="sale => directPrint(sale, 'copy')" :initial-tab="opsTab ?? (fiscalBlocked ? 'fiscal' : undefined)"
      :settings="settings" @settings="settings = $event"
      :has-terminal="!!storage.terminal" @terminal="openTool('terminal')"
      :has-devices="!!storage.devices" @setup="openTool('setup')" @devices="openTool('devices')" @completed="setup.mark($event)"
      :draft-open="!!draft.lines.length || !!parked" :open-draft="openDraft" @restored="emit('restored')"
      @shift-state="shiftOpen = $event" @changed="checkBackup(); updateFiscal()" @close="opsTab = undefined; closeDialog(); updateFiscal()" />
    <ReceiptDialog v-if="preview" :sale="preview.sale" :business="preview.sale.business" :mode="preview.mode"
      @printed="markPrinted" @close="closeReceipt" />
    <SalesHistory v-if="modal === 'history'" :commissioned="commissioned" :closed="closed" :key="cursors.length" :sales="sales" :busy="busy" :error="error"
      :shift-closed="!!storage?.operations && !shiftOpen"
      :filters="historyQuery" :search-number="historyQuery.number" :operator-required="staff.required.value" :search-date="historyQuery.date" @search="showHistory([], $event)" @receipt="showReceipt"
      :has-more="hasMore" :has-previous="!!cursors.length" @next-page="nextPage"
      @previous-page="showHistory(cursors.slice(0, -1))" @confirm-refund="refund" @check-refund="checkRefund"
      @reverse="reverse" @close="closeDialog" />
  </div>
</template>

<style>
body { margin: 0; }

.register-screen {
  --ink: #122840;
  --muted: #53687f;
  --line: #dde4ed;
  --primary: #175cd3;
  --spacing: clamp(14px, 1.65vw, 28px);
  position: fixed;
  inset: 0;
  display: flex;
  flex-direction: column;
  background: #f3f6fa;
  color: var(--ink);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
  user-select: none;
  -webkit-user-select: none;
}

.register-screen input, .register-screen textarea { user-select: text; -webkit-user-select: text; }
.register-screen * { box-sizing: border-box; }
.register-screen :is(h1, h2, p) { margin: 0; }
.register-screen h2 { font-size: clamp(1.17rem, 1.55vw, 1.48rem); letter-spacing: -.025em; }
.register-screen button {
  font: inherit;
  color: inherit;
  cursor: pointer;
  touch-action: manipulation;
  transition: filter .12s, transform .08s;
}
.register-screen button:hover:enabled { filter: brightness(.965); }
.register-screen button:active:enabled { transform: scale(.97); filter: brightness(.92); }
.register-screen button:focus-visible { outline: 3px solid var(--primary); outline-offset: 2px; }
.register-screen button:disabled { cursor: default; }
</style>

<style scoped>
.setup-layer { position: fixed; inset: 0; z-index: 60; background: #f3f6fa; }
.devices-layer { display: flex; flex-direction: column; }
.devices-layer header { display: flex; align-items: center; justify-content: space-between; padding: 10px 20px; background: white; }
.devices-layer header p { color: #942627; font-weight: 650; max-width: 46%; }
.devices-layer button.options { width: auto; min-height: 52px; margin: 0; }
.device-scroll { overflow: auto; padding: 16px 20px; }
.device-scroll > section { max-width: 1080px; margin-inline: auto; }
.catalog-recovery { position: fixed; inset: 0; z-index: 80; display: grid; place-items: center; background: #12284087; }
.catalog-recovery section { padding: 24px; max-width: 430px; background: white; border-radius: 16px; }
.catalog-recovery p { margin-bottom: 16px; }
.backup-warning { display: flex; gap: 12px; align-items: center; justify-content: center; background: #fff1d6; color: #784309; }
.backup-warning button { min-height: 44px; font-weight: 700; background: none; text-decoration: underline; border: 0; }
.fiscal-alert {
  display: flex;
  align-items: center;
  gap: 14px;
  padding: 10px var(--spacing);
  border-bottom: 3px solid #b42318;
  background: #ffebeb;
  color: #7a1711;
}
.fiscal-alert > svg { flex: none; color: #b42318; }
.fiscal-alert > div { flex: 1 1 auto; min-width: 0; }
.fiscal-alert h2 { font-size: 1.15rem !important; color: #7a1711; }
.fiscal-alert p { margin: 2px 0 0; font-size: .92rem; font-weight: 600; line-height: 1.35; }
.fiscal-alert.overdue .fiscal-alert-report { font-weight: 800; }
.fiscal-alert-open {
  flex: none;
  min-height: 52px;
  padding: 0 16px;
  border: 0;
  border-radius: 12px;
  background: #b42318;
  color: white !important;
  font-weight: 800 !important;
}

.tap-shield { position: fixed; inset: 0; z-index: 99; touch-action: none; }
.storage-screen {
  display: grid;
  grid-template-rows: minmax(0, 1fr);
  place-items: center;
  flex: 1;
  min-height: 0;
  padding: var(--spacing);
}
.storage-screen section {
  max-width: 460px;
  padding: 28px;
  border: 1px solid var(--line);
  border-radius: 18px;
  background: white;
}
.storage-screen .blocked-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
  max-height: 100%;
  min-height: 0;
  padding: 22px 24px;
}
.blocked-body { min-height: 0; overflow-y: auto; overscroll-behavior: contain; padding-right: 4px; }
.blocked-card .retry { flex: none; }
.storage-screen .blocked-body p:last-child, .held-steps:last-child { margin-bottom: 0; }
.storage-screen p { margin: 16px 0; line-height: 1.5; }
.held-order { display: grid; gap: 6px; margin: 0; padding: 12px 14px; border-radius: 12px; background: #f2f6fc; }
.held-order div { display: grid; grid-template-columns: 96px 1fr; gap: 8px; }
.held-order dt { color: var(--muted); font-weight: 650; }
.held-order dd { margin: 0; overflow-wrap: anywhere; }
.held-total { font-weight: 750; }
.storage-screen p.held-intro { margin: 14px 0 6px; font-weight: 650; }
.held-steps { margin: 0 0 18px; padding-left: 22px; line-height: 1.5; }
.clear-button.confirming { background: #ffebeb; color: #942627; border-color: #f3b9b9; }

.topbar, .nav-button, .options, time, .order-head, .clear-button, .checkout-button, .total-row {
  display: flex;
  align-items: center;
  gap: 9px;
}

.topbar {
  background: #122840;
  color: white;
  padding: 0 var(--spacing);
  min-height: clamp(62px, 8.5vh, 78px);
  gap: 12px;
}

h1 { font-size: 1.5rem; letter-spacing: -.04em; font-weight: 800; }
.mode-badge.active { background: #d3fbe8; color: #15583d; }
.mode-badge.failure { background: #fee2e2; color: #991b1b; }
.mode-badge {
  background: #ffdb8d;
  color: #573100;
  padding: 5px 12px;
  border-radius: 20px;
  font-size: .88rem;
  font-weight: 750;
}
button.nav-button {
  background: #203d5c;
  border: 1px solid #47617e;
  min-height: 52px;
  padding: 0 14px;
  border-radius: 10px;
  font-weight: 650;
}
.nav-button:disabled { opacity: .6; }
.operations, .mode-badge + .catalog { margin-left: auto; }
.shift-dot { width: 9px; height: 9px; border-radius: 50%; background: #ffdb8d; }
.shift-dot.opened { background: #64e6ac; }
.receipt-tools { display: flex; gap: 8px; }
.receipt-tools button { justify-content: center; }
@media (max-width: 1100px) {
  .topbar { gap: 8px; }
  h1 { font-size: 1.22rem; }
  button.nav-button { padding-inline: 10px; gap: 6px; white-space: nowrap; }
  .mode-badge { padding-inline: 8px; }
  .topbar time { margin-left: 0; padding-left: 10px; }
}
@media (max-width: 990px) {
  .topbar { gap: 8px; }
  button.nav-button { padding-inline: 9px; }
  time { padding-left: 10px; margin-left: 0; }
}
.order-head h2, .options span {
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
}
.order-head > :not(h2), .options > :not(span) { flex-shrink: 0; }
button.options {
  background: #f3f7fc;
  color: #164eb2;
  min-height: 44px;
  padding: 0 12px;
  border: 1px solid #d5e3f7;
  border-radius: 10px;
  width: 100%;
  margin-bottom: 12px;
  font-size: .94rem;
  font-weight: 650;
}
.options strong { margin-left: auto; }
.order-panel { min-width: 0; }
.notice { overflow-wrap: anywhere; max-height: 120px; overflow-y: auto; }

time {
  border-left: 1px solid #495d73;
  padding-left: 20px;
  margin-left: 8px;
  font-size: 1.1rem;
  font-weight: 650;
}

@media (max-width: 1200px) {
  .topbar time { flex-direction: column; white-space: nowrap; gap: 0; }
  time span { font-size: .85rem; }
  time b, time svg { display: none; }
}
@media (max-width: 1000px) {
  .topbar > img { display: none; }
}
@media (max-width: 1100px) {
  .staffed:has(.manual-drawer) .operator { max-width: 130px; }
  .staffed:has(.manual-drawer) .nav-button { font-size: .9rem; }
}
@media (max-width: 1240px) {
  .staffed > img, .staffed > h1, .staffed .nav-button svg { display: none; }
  .staffed { gap: 6px; }
  .staffed button.nav-button { padding-inline: 8px; }
}
.workspace {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(340px, 36%) minmax(0, 1fr);
  gap: var(--spacing);
  padding: var(--spacing);
}

.order-panel {
  display: flex;
  flex-direction: column;
  background: white;
  min-height: 0;
  border: 1px solid var(--line);
  border-radius: 18px;
  box-shadow: 0 4px 14px #1a34540a;
}

.order-head {
  padding: 10px var(--spacing);
  border-bottom: 1px solid var(--line);
}

.count {
  padding: 3px 8px;
  min-width: 26px;
  text-align: center;
  border-radius: 9px;
  background: #eaf2ff;
  color: #164eb2;
  font-size: .9rem;
  font-weight: 750;
}

button.clear-button {
  margin-left: auto;
  margin-right: -6px;
  background: transparent;
  border: 0;
  border-radius: 8px;
  min-height: 44px;
  font-weight: 650;
  font-size: .93rem;
  color: #bc3036;
  gap: 6px;
}
.clear-button:disabled { color: #748191; }
.clear-button:hover:enabled { background: #ffeded; }
.checkout {
  flex: 0 1 auto;
  min-height: 0;
  display: flex;
  flex-direction: column;
  padding: var(--spacing) var(--spacing) 12px;
  border-top: 1px solid var(--line);
}
.checkout-messages {
  flex: 0 1 auto;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.checkout-messages:not(:empty) { margin-bottom: 2px; }
.checkout > :not(.checkout-messages) { flex: none; }
p.notice {
  margin-bottom: 12px;
  padding: 12px;
  border-radius: 10px;
  font-size: .95rem;
  font-weight: 600;
}
.notice--success { background: #e1f7ee; color: #106449; }
.notice--error { background: #ffebeb; color: #942627; }
.notice--warning { background: #fff1d6; color: #7a4100; }
.notice--info { background: #e8f1ff; color: #164eb2; }
.total-row {
  flex-wrap: wrap;
  justify-content: space-between;
  margin-bottom: 14px;
  font-size: 1.06rem;
  font-weight: 650;
}
.total-value {
  margin-left: auto;
  font-size: clamp(2rem, 3vw, 2.8rem);
  line-height: 1.1;
  letter-spacing: -.045em;
  font-weight: 800;
}
.total-value--open {
  font-size: clamp(1.3rem, 2vw, 1.7rem);
  letter-spacing: -.02em;
  color: #7a4100;
}

.checkout-actions {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 9px;
}
.checkout-actions .direct-card {
  min-height: 52px;
  padding: 8px 0;
  border: 1px solid #b5c6db;
  border-radius: 12px;
  background: #eaf2ff;
  color: #164eb2;
  font-size: .9375rem;
  font-weight: 700;
  line-height: 1.2;
  white-space: nowrap;
}
.checkout-actions .card-manual:first-child,
.checkout-actions .checkout-button { grid-column: 1 / -1; }
.checkout-actions .direct-card + .checkout-button {
  min-height: 58px;
  font-size: 1.25rem;
}
button.checkout-button {
  justify-content: center;
  width: 100%;
  min-height: clamp(60px, 8vh, 76px);
  border: none;
  border-radius: 12px;
  background: var(--primary);
  color: white;
  font-size: 1.3rem;
  font-weight: 750;
}
.checkout-button:disabled { background: #dce7f6; color: #506882; }
p.demo-hint {
  margin-top: 10px;
  font-size: .82rem;
  color: var(--muted);
  text-align: center;
}
</style>
