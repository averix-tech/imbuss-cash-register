<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, shallowRef } from 'vue'
import { Clock3, History, PauseCircle, ReceiptText, StickyNote, Trash2, Wallet } from '@lucide/vue'
import '@fontsource-variable/dm-sans'
import { PRODUCT_CATEGORIES, PRODUCTS } from '../domain/catalog'
import {
  addProduct, calculateOrderSummary, createOrderDraft, createParkedOrder, createRequestId,
  createSaleRequest, createSaleResult, formatEuro, incrementLine, removeLine, rateForSelection,
  type Checkout, type OrderDraft, type ParkedOrder, type Payment, type SaleLine,
  type SaleRequest, type SaleResult,
} from '../domain/register'
import type { LineUpdate, OrderOptionsValue, RegisterStorage, SaleHistoryEntry, StornoPayload } from './register/types'
import { historyEntries } from './register/history'
import OrderList from './register/OrderList.vue'
import ProductGrid from './register/ProductGrid.vue'
import LineEditor from './register/LineEditor.vue'
import OrderOptions from './register/OrderOptions.vue'
import ParkedOrders from './register/ParkedOrders.vue'
import SettlementDialog from './register/SettlementDialog.vue'
import PaymentDialog from './register/PaymentDialog.vue'
import SalesHistory from './register/SalesHistory.vue'

const props = defineProps<{
  storage?: RegisterStorage
  recoverCheckout?: () => Promise<Checkout | null>
  saveSale: (request: SaleRequest, previousId: string | null) => Promise<SaleResult>
}>()

const clock = new Intl.DateTimeFormat('de-AT', {
  timeZone: 'Europe/Vienna', hour: '2-digit', minute: '2-digit',
})
const time = ref(clock.format())
let timer: ReturnType<typeof setInterval>
onMounted(() => {
  timer = setInterval(() => { time.value = clock.format() }, 1000)
  void recover()
})
onUnmounted(() => clearInterval(timer))

const draft = ref<OrderDraft>(createOrderDraft([]))
const summary = computed(() => calculateOrderSummary(draft.value))
const parked = ref<ParkedOrder>()
const orders = ref<ParkedOrder[]>([])
const sales = ref<SaleHistoryEntry[]>([])
const phase = ref<'checking' | 'blocked' | 'editing' | 'saving' | 'pending' | 'confirmed'>(
  props.recoverCheckout ? 'checking' : 'editing',
)
const modal = ref<'park' | 'history' | 'options' | 'line' | 'payment' | 'settlement' | null>(null)
const busy = ref(false)
const locked = computed(() => phase.value !== 'editing' || busy.value || !!modal.value)
const selectedLine = ref<SaleLine>()
const availableExtras = computed(() => PRODUCTS.find(p => p.productId === selectedLine.value?.productId)?.extras)
const success = ref('')
const error = ref('')
const reservation = shallowRef<SaleRequest>()
const recovered = ref(false)
const cardConfirmed = ref(false)
const hasMore = ref(false)
const cursors = ref<number[]>([])
const shield = ref(false)
let shieldTimer: ReturnType<typeof setTimeout>
onUnmounted(() => clearTimeout(shieldTimer))
function suppressFollowupTap() {
  shield.value = true
  clearTimeout(shieldTimer)
  shieldTimer = setTimeout(() => { shield.value = false }, 450)
}
let active: SaleRequest | undefined
let unresolvedPark: ParkedOrder | undefined
let releasing = false
let previousId: string | null = null
let parkId: string | undefined
let changedSincePark = false

function detail(problem: unknown): string {
  if (typeof problem === 'string') return problem
  return problem instanceof Error ? problem.message : 'Bitte prüfen Sie den lokalen Speicher.'
}

function reset() {
  draft.value = createOrderDraft([])
  parked.value = undefined
  reservation.value = undefined
  active = undefined
  parkId = undefined
  success.value = error.value = ''
}

function closeDialog() {
  modal.value = null
  error.value = ''
}

function edit(change: () => SaleLine[], options: OrderOptionsValue = draft.value) {
  if (phase.value !== 'editing' || busy.value || reservation.value || shield.value) return
  try {
    const lines = change()
    if (!lines.length) reset()
    else draft.value = createOrderDraft(lines, options.note, options.discountCents)
    changedSincePark = true
    active = undefined
    success.value = ''
    closeDialog()
  } catch (problem) {
    error.value = detail(problem)
  }
}

function openEditor(id: string) {
  selectedLine.value = draft.value.lines.find(line => line.lineId === id)
  error.value = ''
  modal.value = 'line'
}

function updateLine(update: LineUpdate) {
  edit(() => draft.value.lines.map(line => {
    if (line.lineId !== update.lineId) return line
    const product = PRODUCTS.find(p => p.productId === line.productId)
    if (!product) throw new Error('Artikel fehlt im Sortiment.')
    return { ...line, ...update, vatRate: rateForSelection(product, update.extras) }
  }))
}

async function run(action: (store: RegisterStorage) => Promise<void>) {
  if (busy.value) return
  busy.value = true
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
    changedSincePark = false
  } catch (problem) {
    // Bis zur Rückleseprüfung bleibt auch eine neu erzeugte Park-ID gebunden.
    modal.value = null
    phase.value = 'blocked'
    throw problem
  }
}

function park(name: string) {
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
  changedSincePark = false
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
    changedSincePark = !sameOrder(found, expected)
  } else if (parked.value) throw new Error('Die gespeicherte Bestellung fehlt.')
  unresolvedPark = undefined
  error.value = found && !changedSincePark
    ? 'Parkbestellung gespeichert und wieder geöffnet.'
    : 'Änderungen nicht gespeichert. Bitte erneut parken.'
  phase.value = 'editing'
}

function discard(id: string) {
  void run(async store => {
    await store.discard(id)
    orders.value = orders.value.filter(o => o.id !== id)
    if (parked.value?.id === id) {
      reset()
      closeDialog()
    }
  })
}

async function loadPage(store: RegisterStorage, ids: number[]) {
  const page = await store.listSales(ids.at(-1))
  sales.value = historyEntries(page.sales)
  hasMore.value = page.hasMore
  cursors.value = ids
  modal.value = 'history'
}

function showHistory(ids: number[] = []) {
  void run(store => loadPage(store, ids))
}

function nextPage() {
  const last = sales.value.at(-1)
  if (hasMore.value && last) showHistory([...cursors.value, last.saleId])
}

function refund(id: number) {
  void run(async store => {
    await store.confirmRefund(id)
    await loadPage(store, cursors.value)
  })
}

const reversals = new Map<number, { id: string, reason: string }>()
function reverse(payload: StornoPayload) {
  void run(async store => {
    const original = sales.value.find(sale => sale.saleId === payload.saleId)
    if (!original || original.reversed) throw new Error('Verkauf nicht verfügbar.')
    const attempt = reversals.get(payload.saleId) ?? { id: createRequestId(), reason: payload.reason }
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
    const result = await book().catch(book)
    reversals.delete(payload.saleId)
    closeDialog()
    success.value = 'Verkauf Nr. ' + payload.saleId + ' storniert · Gegenbuchung Nr. ' + result.saleId
    if (original.payments.some(p => p.method === 'card')) {
      success.value += ' · Kartenerstattung offen. Bitte im Verlauf bestätigen.'
    }
  })
}

function confirmSale(request: SaleRequest, result: SaleResult, recovered: boolean, reversal?: number | null) {
  const expected = createSaleResult(request, result.saleId)
  if (result.requestId !== request.requestId || result.totalCents !== expected.totalCents
    || result.changeCents !== expected.changeCents) {
    throw new Error('Die Bestätigung stimmt nicht mit der aktuellen Zahlung überein.')
  }
  if (!recovered) suppressFollowupTap()
  previousId = request.requestId
  reset()
  closeDialog()
  const change = result.changeCents ? ' · Rückgeld ' + formatEuro(result.changeCents) : ''
  const methods = request.payments.map(p => p.method === 'cash' ? 'Bar' : 'Karte').join(' + ')
  success.value = reversal
    ? 'Verkauf Nr. ' + result.saleId + ' wurde bereits storniert (Nr. ' + reversal + ').'
    : 'Verkauf Nr. ' + result.saleId + ' · ' + formatEuro(result.totalCents) + ' · ' + methods + change
  if (reversal && request.payments.some(p => p.method === 'card')) {
    success.value += ' Status der Kartenerstattung im Verlauf prüfen.'
  }
  phase.value = recovered ? 'confirmed' : 'editing'
}

function pending(request: SaleRequest, message: string) {
  active = request
  draft.value = createOrderDraft(request.lines, request.note, request.discountCents)
  const payments = request.payments.map(p =>
    (p.method === 'cash' ? 'Bar ' : 'Karte ') + formatEuro(p.amountCents),
  ).join(' + ')
  error.value = message + ' ' + payments + '. Bitte keine erneute Zahlung anfordern.'
  phase.value = 'pending'
}

async function recover() {
  phase.value = 'checking'
  error.value = ''
  try {
    if (unresolvedPark) {
      await reconcilePark()
      return
    }
    if (!props.recoverCheckout) {
      phase.value = 'editing'
      return
    }
    const current = await props.recoverCheckout()
    if (current?.reserved) {
      const raw = current.request
      const request = createSaleRequest(raw, raw.requestId, raw.payments.map(p => ({ ...p, confirmed: true })), raw.parkedOrderId ?? undefined)
      if (active && JSON.stringify(active) !== JSON.stringify(request)) throw new Error('Abweichende Reservierung.')
      if (request.parkedOrderId && props.storage) {
        const order = (await props.storage.listParked()).find(o => o.id === request.parkedOrderId)
        if (!order) throw new Error('Zugehörige Parkbestellung fehlt.')
        resume(order)
      }
      active = request
      draft.value = createOrderDraft(request.lines, request.note, request.discountCents)
      showReservation(request, true, !!current.cardConfirmed)
      return
    }
    if (releasing) {
      previousId = current?.request.requestId ?? null
      return finishRelease()
    }
    if (reservation.value && !current) throw new Error('Gesicherte Zahlung fehlt. Bitte Speicher prüfen.')
    if (!reservation.value && active && current?.result && current.request.requestId === previousId) {
      active = undefined
      phase.value = 'editing'
      return
    }
    if (!current) {
      previousId = null
      active = undefined
      phase.value = 'editing'
      return
    }
    const raw = current.request
    // Beide Seiten mit gleicher Feldreihenfolge und ohne optionale Nullwerte vergleichen.
    const request = createSaleRequest(raw, raw.requestId, raw.payments, raw.parkedOrderId ?? undefined)
    if (active && JSON.stringify(request) !== JSON.stringify(active)) {
      if (!current.result || request.requestId === active.requestId || current.result.requestId !== request.requestId) {
        throw new Error('Abweichender offener Vorgang. Die aktuelle Bestellung bleibt erhalten. Bitte Speicher prüfen.')
      }
      previousId = request.requestId
      pending(active, 'Die letzte Bestätigung gehört zu einem anderen Verkauf. Aktuelle Buchung fortsetzen.')
      return
    }
    if (current.result) confirmSale(request, current.result, true, current.reversedBySaleId)
    else {
      reservation.value = undefined
      pending(request, 'Buchung noch offen.')
    }
  } catch (problem) {
    error.value = detail(problem)
    phase.value = 'blocked'
  }
}

async function save(request: SaleRequest) {
  active = request
  phase.value = 'saving'
  error.value = success.value = ''
  try {
    const result = await props.saveSale(request, previousId)
    confirmSale(request, result, false)
  } catch (problem) {
    modal.value = null
    error.value = detail(problem)
    phase.value = props.recoverCheckout ? 'blocked' : 'editing'
    if (!props.recoverCheckout) reservation.value = undefined
  }
}

function showReservation(request: SaleRequest, restored: boolean, confirmed: boolean) {
  reservation.value = request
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

function reserve(payments: Payment[]) {
  if (phase.value !== 'editing' || busy.value || unresolvedPark || modal.value !== 'payment') return
  journal(async store => {
    const request = createSaleRequest(draft.value, active?.requestId ?? createRequestId(),
      payments.map(p => ({ ...p, confirmed: true })), parked.value?.id)
    active = request
    const id = await store.reserve({ ...request, payments }, previousId)
    if (id !== request.requestId) throw new Error('Abweichende Zahlungsreservierung.')
    showReservation(request, false, false)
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
  if (!order) return
  journal(async store => {
    releasing = true
    previousId = await store.release(order.requestId)
    finishRelease()
  })
}

function confirmCard() {
  const order = reservation.value
  if (!order) return
  journal(async store => {
    await store.confirmCard(order.requestId)
    cardConfirmed.value = true
  })
}

function settle() {
  const order = reservation.value
  if (!order || busy.value || phase.value !== 'editing') return
  if (!cardConfirmed.value && order.payments.some(p => p.method === 'card')) return
  void save(order)
}

function checkout() {
  if (phase.value === 'confirmed') {
    phase.value = 'editing'
    success.value = ''
  } else if (phase.value === 'pending' && active) {
    void save(active)
  } else if (!locked.value && summary.value.itemCount) {
    error.value = ''
    const order = parked.value
    if (order && changedSincePark) {
      // Änderungen sichern, bevor eine externe Zahlung angefordert wird.
      void run(async store => {
        await persistDraft(store, order.name)
        modal.value = 'payment'
      })
    } else modal.value = 'payment'
  }
}
</script>

<template>
  <div class="register-screen" :aria-busy="busy || phase === 'saving' || phase === 'checking'">
    <div v-if="shield" class="tap-shield" aria-hidden="true" />
    <header class="topbar" :inert="!!modal">
      <img src="/stand.svg" width="40" height="40" alt="">
      <h1>Imbuss-bude</h1>
      <span class="mode-badge">Demomodus</span>
      <button class="nav-button park" :disabled="locked" @click="showParked"><PauseCircle :size="19" /> Parken & öffnen</button>
      <button class="nav-button history" :disabled="locked" @click="showHistory()"><History :size="19" /> Verlauf</button>
      <time><Clock3 :size="18" /> {{ time }}</time>
    </header>

    <div v-if="phase === 'checking'" class="storage-screen" role="status">Buchungsstatus wird geprüft …</div>
    <div v-else-if="phase === 'blocked'" class="storage-screen">
      <section role="alertdialog" aria-modal="true" aria-labelledby="problem" aria-describedby="hint">
        <h2 id="problem">{{ unresolvedPark ? 'Parkbestellung prüfen' : active ? 'Buchungsstatus ungeklärt' : 'Kasse nicht bereit' }}</h2>
        <p id="hint">{{ error }}</p>
        <p v-if="active">Bitte keine Zahlung wiederholen. Prüfen Sie zuerst die letzte Buchung.</p>
        <button type="button" class="checkout-button retry" @click="recover">Erneut prüfen</button>
      </section>
    </div>

    <main v-else class="workspace" :inert="!!modal">
      <section class="order-panel" aria-labelledby="order-heading">
        <header class="order-head">
          <ReceiptText :size="23" />
          <h2 id="order-heading">{{ parked?.name ?? 'Bestellung' }}</h2>
          <span class="count" :aria-label="summary.itemCount + ' Artikel'">{{ summary.itemCount }}</span>
          <button type="button" class="clear-button" :disabled="locked || !summary.itemCount" @click="reset">
            <Trash2 :size="17" /> Leeren
          </button>
        </header>

        <OrderList
          :lines="draft.lines"
          :disabled="phase !== 'editing' || busy"
          @increment="id => edit(() => incrementLine(draft.lines, id))"
          @decrement="id => edit(() => incrementLine(draft.lines, id, -1))"
          @remove="id => edit(() => removeLine(draft.lines, id))"
          @edit="openEditor"
        />

        <footer class="checkout">
          <p v-if="success" class="notice notice--success" role="status">{{ success }}</p>
          <p v-if="error && !modal" class="notice notice--error" role="alert">{{ error }}</p>
          <button v-if="summary.itemCount" class="options" :disabled="locked" @click="error = ''; modal = 'options'">
            <StickyNote :size="18" />
            <span>{{ draft.note || 'Notiz und Rabatt' }}</span>
            <strong v-if="draft.discountCents">−{{ formatEuro(draft.discountCents) }}</strong>
          </button>
          <div class="total-row" aria-live="polite">
            <span>Gesamtsumme</span>
            <strong class="total-value">{{ formatEuro(summary.totalCents) }}</strong>
          </div>
          <button
            type="button"
            class="checkout-button"
            :disabled="busy || !!modal || phase === 'saving' || (!summary.itemCount && phase !== 'confirmed')"
            @click="checkout"
          >
            <Wallet :size="26" />
            <span v-if="phase === 'confirmed'">Neue Bestellung</span>
            <span v-else-if="phase === 'pending'">Verkauf fortsetzen</span>
            <span v-else>{{ phase === 'saving' ? 'Wird gespeichert …' : 'Kassieren' }}</span>
          </button>
          <p class="demo-hint">Nur für Tests · Kein gültiger Kassenbeleg</p>
        </footer>
      </section>

      <ProductGrid
        :products="PRODUCTS"
        :categories="PRODUCT_CATEGORIES"
        :disabled="locked || shield"
        @select="product => edit(() => addProduct(draft.lines, product))"
      />
    </main>
    <LineEditor v-if="modal === 'line' && selectedLine" :line="selectedLine" :available-extras="availableExtras"
      :error="error" @save="updateLine" @cancel="closeDialog" />
    <OrderOptions v-if="modal === 'options'" :note="draft.note" :discount-cents="draft.discountCents"
      :subtotal-cents="summary.subtotalCents" :error="error" @save="options => edit(() => draft.lines, options)" @cancel="closeDialog" />
    <ParkedOrders v-if="modal === 'park'" :draft="draft" :orders="orders" :current-name="parked?.name"
      :busy="busy" :error="error" @park="park" @resume="resume" @discard="discard" @close="closeDialog" />
    <PaymentDialog v-if="modal === 'payment'" :total-cents="summary.totalCents" :vat-groups="summary.vatGroups"
      :busy="busy" :error="error" @reserve="reserve" @cancel="closeDialog" />
    <SettlementDialog v-if="modal === 'settlement' && reservation" :request="reservation" :recovered="recovered"
      :busy="busy || phase === 'saving'" :card-confirmed="cardConfirmed"
      @card="confirmCard" @release="release" @settle="settle" />
    <SalesHistory v-if="modal === 'history'" :key="cursors.length" :sales="sales" :busy="busy" :error="error"
      :has-more="hasMore" :has-previous="!!cursors.length" @next-page="nextPage"
      @previous-page="showHistory(cursors.slice(0, -1))" @confirm-refund="refund"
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
.tap-shield { position: fixed; inset: 0; z-index: 99; touch-action: none; }
.storage-screen {
  display: grid;
  place-items: center;
  flex: 1;
  padding: var(--spacing);
}
.storage-screen section {
  max-width: 460px;
  padding: 28px;
  border: 1px solid var(--line);
  border-radius: 18px;
  background: white;
}
.storage-screen p { margin: 16px 0; line-height: 1.5; }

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
  min-height: 44px;
  padding: 0 14px;
  border-radius: 10px;
  font-weight: 650;
}
.nav-button:disabled { opacity: .6; }
.park { margin-left: auto; }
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
  padding: var(--spacing) var(--spacing) 12px;
  border-top: 1px solid var(--line);
}
p.notice {
  margin-bottom: 12px;
  padding: 12px;
  border-radius: 10px;
  font-size: .95rem;
  font-weight: 600;
}
.notice--success { background: #e1f7ee; color: #106449; }
.notice--error { background: #ffebeb; color: #942627; }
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
