<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { Banknote, Clock3, Database, ReceiptText, Trash2 } from '@lucide/vue'
import '@fontsource-variable/dm-sans'
import { PRODUCT_CATEGORIES, PRODUCTS, type Product } from '../domain/catalog'
import {
  addProduct,
  calculateTotalCents,
  countItems,
  createSaleRequest,
  formatEuro,
  incrementLine,
  nextRequestId,
  removeLine,
  type Checkout,
  type SaleLine,
  type SaleRequest,
  type SaleResult,
} from '../domain/register'
import OrderList from './register/OrderList.vue'
import ProductGrid from './register/ProductGrid.vue'

const props = defineProps<{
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
})
onUnmounted(() => clearInterval(timer))

const lines = ref<SaleLine[]>([])
const phase = ref<'checking' | 'blocked' | 'editing' | 'saving' | 'pending' | 'confirmed'>(
  props.recoverCheckout ? 'checking' : 'editing',
)
const locked = computed(() => phase.value !== 'editing')
const successMessage = ref('')
const errorMessage = ref('')
let activeRequestId: string | null = null
let previousId: string | null = null

const totalCents = computed(() => calculateTotalCents(lines.value))
const itemCount = computed(() => countItems(lines.value))
const orderEmpty = computed(() => lines.value.length === 0)

function detail(error: unknown): string {
  if (typeof error === 'string') return error
  return error instanceof Error ? error.message : 'Bitte prüfen Sie den lokalen Speicher.'
}

function confirmSale(id: string, result: SaleResult, recovered: boolean) {
  lines.value = []
  activeRequestId = null
  previousId = id
  successMessage.value = `Demo-Verkauf Nr. ${result.saleId} über ${formatEuro(result.totalCents)} ${recovered ? 'bereits ' : ''}bar gespeichert.`
  phase.value = recovered ? 'confirmed' : 'editing'
}

async function recover() {
  if (!props.recoverCheckout) return
  phase.value = 'checking'
  errorMessage.value = ''
  try {
    const current = await props.recoverCheckout()
    // Falls schon das Schreiben des Journals scheiterte, ist dieser Versuch
    // nie zur Verkaufsdatenbank gelangt. Den Warenkorb dann beibehalten.
    if (!current || (activeRequestId && current.request.requestId === previousId)) {
      previousId = current?.request.requestId ?? null
      phase.value = 'editing'
      if (activeRequestId) errorMessage.value = 'Verkauf nicht gespeichert. Bitte erneut kassieren.'
    } else if (current.result) {
      confirmSale(current.request.requestId, current.result, true)
    } else {
      activeRequestId = current.request.requestId
      lines.value = current.request.lines
      errorMessage.value = 'Dieser Barverkauf ist noch offen. Bitte mit derselben Bestellung fortsetzen.'
      phase.value = 'pending'
    }
  } catch (error) {
    errorMessage.value = detail(error)
    phase.value = 'blocked'
  }
}

onMounted(recover)

function edit(change: () => SaleLine[]) {
  if (locked.value) return
  try {
    lines.value = change()
    activeRequestId = null
    successMessage.value = ''
    errorMessage.value = ''
  } catch (error) {
    errorMessage.value = detail(error)
  }
}

function handleSelectProduct(product: Product) {
  edit(() => addProduct(lines.value, product))
}

function handleIncrement(productId: string) {
  edit(() => incrementLine(lines.value, productId, 1))
}

function handleDecrement(productId: string) {
  if (lines.value.some(line => line.productId === productId && line.quantity > 1)) {
    edit(() => incrementLine(lines.value, productId, -1))
  }
}

function handleRemove(productId: string) {
  edit(() => removeLine(lines.value, productId))
}

async function handleCheckout() {
  if (phase.value === 'confirmed') {
    phase.value = 'editing'
    successMessage.value = ''
    return
  }
  if ((locked.value && phase.value !== 'pending') || orderEmpty.value) return
  errorMessage.value = ''
  successMessage.value = ''
  phase.value = 'saving'
  try {
    activeRequestId = nextRequestId(activeRequestId)
    const request = createSaleRequest(lines.value, activeRequestId)
    const result = await props.saveSale(request, previousId)
    confirmSale(request.requestId, result, false)
  } catch (error) {
    errorMessage.value = detail(error)
    phase.value = props.recoverCheckout ? 'blocked' : 'editing'
  }
}
</script>

<template>
  <div class="register-screen" :aria-busy="phase === 'saving' || phase === 'checking'">
    <header class="topbar">
      <img src="/stand.svg" width="40" height="40" alt="">
      <h1>Imbuss-bude</h1>
      <span class="mode-badge">Demomodus</span>
      <span class="storage"><Database :size="17" /> Lokaler Speicher</span>
      <time><Clock3 :size="18" /> {{ time }}</time>
    </header>

    <div v-if="phase === 'checking'" class="storage-screen" role="status">Buchungsstatus wird geprüft …</div>
    <div v-else-if="phase === 'blocked'" class="storage-screen">
      <section role="alertdialog" aria-modal="true" aria-labelledby="problem" aria-describedby="hint">
        <h2 id="problem">{{ activeRequestId ? 'Buchungsstatus ungeklärt' : 'Kasse nicht bereit' }}</h2>
        <p id="hint">{{ errorMessage }}</p>
        <p v-if="activeRequestId">Bitte nicht erneut eingeben. Die Kasse prüft zuerst die letzte Buchung.</p>
        <button type="button" class="checkout-button retry" @click="recover">Erneut prüfen</button>
      </section>
    </div>

    <main v-else class="workspace">
      <section class="order-panel" aria-labelledby="order-heading">
        <header class="order-head">
          <ReceiptText :size="23" />
          <h2 id="order-heading">Bestellung</h2>
          <span class="count" :aria-label="`${itemCount} Artikel`">{{ itemCount }}</span>
          <button type="button" class="clear-button" :disabled="locked || orderEmpty" @click="edit(() => [])">
            <Trash2 :size="17" /> Leeren
          </button>
        </header>

        <OrderList
          :lines="lines"
          :disabled="locked"
          @increment="handleIncrement"
          @decrement="handleDecrement"
          @remove="handleRemove"
        />

        <footer class="checkout">
          <p v-if="successMessage" class="notice notice--success" role="status">{{ successMessage }}</p>
          <p v-if="errorMessage" class="notice notice--error" role="alert">{{ errorMessage }}</p>
          <div class="total-row" aria-live="polite">
            <span>Gesamtsumme</span>
            <strong class="total-value">{{ formatEuro(totalCents) }}</strong>
          </div>
          <button
            type="button"
            class="checkout-button"
            :disabled="phase === 'saving' || (orderEmpty && phase !== 'confirmed')"
            @click="handleCheckout"
          >
            <Banknote :size="26" />
            <span v-if="phase === 'confirmed'">Neue Bestellung</span>
            <span v-else-if="phase === 'pending'">Verkauf fortsetzen</span>
            <span v-else>{{ phase === 'saving' ? 'Wird gespeichert …' : 'Bar kassieren' }}</span>
          </button>
          <p class="demo-hint">Nur für Tests · Kein gültiger Kassenbeleg</p>
        </footer>
      </section>

      <ProductGrid
        :products="PRODUCTS"
        :categories="PRODUCT_CATEGORIES"
        :disabled="locked"
        @select="handleSelectProduct"
      />
    </main>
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

.topbar, .storage, time, .order-head, .clear-button, .checkout-button, .total-row {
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
.storage { margin-left: auto; font-size: .9rem; color: #d3deeb; }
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
