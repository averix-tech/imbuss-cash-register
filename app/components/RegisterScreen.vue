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
  type SaleLine,
  type SaleRequest,
  type SaleResult,
} from '../domain/register'
import OrderList from './register/OrderList.vue'
import ProductGrid from './register/ProductGrid.vue'

const props = defineProps<{
  saveSale: (request: SaleRequest) => Promise<SaleResult>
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
const isSaving = ref(false)
const successMessage = ref('')
const errorMessage = ref('')
let activeRequestId: string | null = null

const totalCents = computed(() => calculateTotalCents(lines.value))
const itemCount = computed(() => countItems(lines.value))
const orderEmpty = computed(() => lines.value.length === 0)

function startNewAttempt(): void {
  activeRequestId = null
  successMessage.value = ''
  errorMessage.value = ''
}

function handleSelectProduct(product: Product): void {
  if (isSaving.value) return
  startNewAttempt()
  lines.value = addProduct(lines.value, product)
}

function handleIncrement(productId: string): void {
  if (isSaving.value) return
  startNewAttempt()
  lines.value = incrementLine(lines.value, productId, 1)
}

function handleDecrement(productId: string): void {
  if (isSaving.value) return
  const line = lines.value.find(item => item.productId === productId)
  if (!line || line.quantity <= 1) return
  startNewAttempt()
  lines.value = incrementLine(lines.value, productId, -1)
}

function handleRemove(productId: string): void {
  if (isSaving.value) return
  startNewAttempt()
  lines.value = removeLine(lines.value, productId)
}

function handleClear(): void {
  if (isSaving.value || orderEmpty.value) return
  startNewAttempt()
  lines.value = []
}

async function handleCheckout(): Promise<void> {
  if (isSaving.value || orderEmpty.value) return

  errorMessage.value = ''
  successMessage.value = ''
  isSaving.value = true

  try {
    activeRequestId = nextRequestId(activeRequestId)
    const request = createSaleRequest(lines.value, activeRequestId)
    const result = await props.saveSale(request)

    lines.value = []
    activeRequestId = null
    successMessage.value = `Demo-Verkauf Nr. ${result.saleId} über ${formatEuro(result.totalCents)} bar gespeichert.`
  } catch (error) {
    const detail =
      error instanceof Error ? error.message : 'Bitte prüfen Sie den lokalen Speicher.'
    errorMessage.value = `Speichern fehlgeschlagen. ${detail} Die Bestellung bleibt erhalten.`
  } finally {
    isSaving.value = false
  }
}
</script>

<template>
  <div class="register-screen" :aria-busy="isSaving">
    <header class="topbar">
      <img src="/stand.svg" width="40" height="40" alt="">
      <h1>Imbuss-bude</h1>
      <span class="mode-badge">Demomodus</span>
      <span class="storage"><Database :size="17" /> Lokaler Speicher</span>
      <time><Clock3 :size="18" /> {{ time }}</time>
    </header>

    <main class="workspace">
      <section class="order-panel" aria-labelledby="order-heading">
        <header class="order-head">
          <ReceiptText :size="23" />
          <h2 id="order-heading">Bestellung</h2>
          <span class="count" :aria-label="`${itemCount} Artikel`">{{ itemCount }}</span>
          <button type="button" class="clear-button" :disabled="isSaving || orderEmpty" @click="handleClear">
            <Trash2 :size="17" /> Leeren
          </button>
        </header>

        <OrderList
          :lines="lines"
          :disabled="isSaving"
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
            :disabled="orderEmpty || isSaving"
            @click="handleCheckout"
          >
            <Banknote :size="26" />
            {{ isSaving ? 'Wird gespeichert …' : 'Bar kassieren' }}
          </button>
          <p class="demo-hint">Nur für Tests · Kein gültiger Kassenbeleg</p>
        </footer>
      </section>

      <ProductGrid
        :products="PRODUCTS"
        :categories="PRODUCT_CATEGORIES"
        :disabled="isSaving"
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
