<script setup lang="ts">
import { ChefHat, Printer, ReceiptText, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { formatEuro } from '../../domain/register'
import type { SaleRecord } from '../register/types'
import { buildReceipt, formatVatRate, isKitchenMode, receiptText, type ReceiptBusiness, type ReceiptMode } from './receipt'

const props = defineProps<{
  sale: SaleRecord
  business: ReceiptBusiness
  mode: ReceiptMode
}>()

const emit = defineEmits<{
  close: []
  printed: []
}>()

const dialog = ref<HTMLElement>()
const printError = ref('')

const receipt = computed(() => buildReceipt(props.sale, props.mode))
const kitchen = computed(() => isKitchenMode(props.mode))
const reprint = computed(() => receipt.value.isCopy)
const title = computed(() => {
  if (kitchen.value) {
    return `Küchenbon Nr. ${receipt.value.receiptNumber}${reprint.value ? ' – Nachdruck' : ''}`
  }
  return receipt.value.isReversal
    ? `Stornobeleg Nr. ${receipt.value.receiptNumber}`
    : `Beleg Nr. ${receipt.value.receiptNumber}`
})
const businessName = computed(() => receiptText(props.business.name).trim())
const businessAddress = computed(() => receiptText(props.business.address).trim())
const registerId = computed(() => receiptText(props.business.registerId).trim())
const kitchenNotes = computed(() => receipt.value.lines.filter(line => line.note).length
  + (receipt.value.orderNote ? 1 : 0))

function extraPrice(cents: number): string {
  return cents === 0 ? 'kostenlos' : `+${formatEuro(cents)}`
}

/** Druckt nur die Vorschau. Es wird nichts gebucht und kein Ereignis ausgelöst. */
function print(): void {
  printError.value = ''
  try {
    window.print()
    if (props.mode === 'original') emit('printed')
  } catch {
    printError.value = 'Drucken ist auf diesem Gerät gerade nicht möglich.'
  }
}

function close(): void {
  emit('close')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.stopPropagation()
  close()
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown, true)
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown, true)
})
</script>

<template>
  <Teleport to="body">
    <div class="receipt-print-host receipt-backdrop">
      <section
        ref="dialog"
        class="receipt-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="receipt-dialog-title"
        tabindex="-1"
      >
        <header class="receipt-dialog-head receipt-screen-only">
          <div class="receipt-head-title">
            <component :is="kitchen ? ChefHat : ReceiptText" :size="22" aria-hidden="true" />
            <div>
              <p class="receipt-eyebrow">
                {{ kitchen ? (reprint ? 'Küche · Nachdruck' : 'Küche') : reprint ? 'Nachdruck' : 'Beleg' }}
              </p>
              <h2 id="receipt-dialog-title">{{ title }}</h2>
            </div>
          </div>
          <button type="button" class="receipt-icon-button" aria-label="Beleg schließen" @click="close">
            <X :size="22" />
          </button>
        </header>

        <div class="receipt-preview">
          <article
            class="receipt-paper"
            :class="{ 'receipt-paper--kitchen': kitchen, 'receipt-paper--reversal': receipt.isReversal }"
            :data-mode="mode"
            aria-label="Belegvorschau"
          >
            <p class="receipt-demo" role="note">DEMO – KEIN FISKALBELEG</p>

            <template v-if="kitchen">
              <header class="receipt-block receipt-center">
                <p class="receipt-kind">KÜCHENBON</p>
                <p v-if="reprint" class="receipt-copy receipt-kitchen-reprint">NACHDRUCK</p>
                <p v-if="reprint" class="receipt-small receipt-reprint-hint">Bereits bestellt – keine neue Bestellung</p>
                <p class="receipt-big-number">Nr. {{ receipt.receiptNumber }}</p>
                <p v-if="receipt.isReversal" class="receipt-flag">
                  STORNO zu Nr. {{ receipt.reversalOfSaleId ?? '–' }} – NICHT ZUBEREITEN
                </p>
                <p v-else-if="sale.isReversed" class="receipt-flag">STORNIERT – NICHT ZUBEREITEN</p>
                <p class="receipt-small">{{ receipt.issuedAt }}<template v-if="registerId"> · Kasse {{ registerId }}</template></p>
              </header>
              <ul class="receipt-lines receipt-kitchen-lines" aria-label="Küchenpositionen">
                <li v-for="line in receipt.lines" :key="line.lineId" class="receipt-line">
                  <p class="receipt-kitchen-item">
                    <strong class="receipt-qty">{{ line.quantity }}×</strong>
                    <bdi>{{ line.name }}</bdi>
                  </p>
                  <p v-for="extra in line.extras" :key="extra.id" class="receipt-kitchen-extra">
                    + <bdi>{{ extra.name }}</bdi>
                  </p>
                  <p v-if="line.note" class="receipt-kitchen-note">Hinweis: <bdi>{{ line.note }}</bdi></p>
                </li>
              </ul>
              <p v-if="receipt.orderNote" class="receipt-block receipt-kitchen-note receipt-order-note">
                Bestellung: <bdi>{{ receipt.orderNote }}</bdi>
              </p>
              <p v-if="reprint" class="receipt-copy receipt-kitchen-reprint">NACHDRUCK</p>
              <p class="receipt-small receipt-center">
                {{ receipt.lines.length }} Position{{ receipt.lines.length === 1 ? '' : 'en' }}
                · {{ kitchenNotes }} Hinweis{{ kitchenNotes === 1 ? '' : 'e' }}
              </p>
            </template>

            <template v-else>
              <p v-if="receipt.isCopy" class="receipt-copy">KOPIE</p>
              <header class="receipt-block receipt-center">
                <p class="receipt-business">{{ businessName }}</p>
                <p v-if="businessAddress" class="receipt-small receipt-address">{{ businessAddress }}</p>
                <p v-if="registerId" class="receipt-small">Kasse: {{ registerId }}</p>
              </header>

              <dl class="receipt-block receipt-meta">
                <div>
                  <dt>{{ receipt.isReversal ? 'Stornobeleg Nr.' : 'Beleg Nr.' }}</dt>
                  <dd class="receipt-number">{{ receipt.receiptNumber }}</dd>
                </div>
                <div>
                  <dt>Datum</dt>
                  <dd>{{ receipt.issuedAt }}</dd>
                </div>
                <template v-if="receipt.isReversal">
                  <div>
                    <dt>Storno zu Beleg Nr.</dt>
                    <dd class="receipt-original-ref">{{ receipt.reversalOfSaleId ?? '–' }}</dd>
                  </div>
                  <div class="receipt-reason">
                    <dt>Grund</dt>
                    <dd><bdi>{{ receipt.reversalReason ?? 'Kein Grund gespeichert' }}</bdi></dd>
                  </div>
                </template>
              </dl>

              <p v-if="receipt.isReversal" class="receipt-flag">STORNO – GEGENBUCHUNG</p>

              <ul class="receipt-lines" aria-label="Belegpositionen">
                <li v-for="line in receipt.lines" :key="line.lineId" class="receipt-line">
                  <div class="receipt-row">
                    <span><bdi>{{ line.name }}</bdi></span>
                    <strong class="receipt-amount">{{ formatEuro(line.amountCents) }}</strong>
                  </div>
                  <div class="receipt-row receipt-small">
                    <span>{{ receipt.isReversal ? '-' : '' }}{{ line.quantity }} × {{ formatEuro(line.unitPriceCents) }}</span>
                    <span>USt {{ formatVatRate(line.vatRate) }}</span>
                  </div>
                  <p v-for="extra in line.extras" :key="extra.id" class="receipt-small receipt-extra">
                    + <bdi>{{ extra.name }}</bdi> ({{ extraPrice(extra.priceCents) }} je Stk.)
                  </p>
                  <p v-if="line.note" class="receipt-small receipt-extra">Hinweis: <bdi>{{ line.note }}</bdi></p>
                </li>
              </ul>

              <dl class="receipt-block receipt-sums">
                <div v-if="receipt.discountCents !== 0">
                  <dt>Zwischensumme</dt>
                  <dd>{{ formatEuro(receipt.subtotalCents) }}</dd>
                </div>
                <div v-if="receipt.discountCents !== 0" class="receipt-discount">
                  <dt>Rabatt</dt>
                  <dd>{{ formatEuro(-receipt.discountCents) }}</dd>
                </div>
                <div class="receipt-total">
                  <dt>{{ receipt.isReversal ? 'STORNO GESAMT' : 'GESAMT' }}</dt>
                  <dd>{{ formatEuro(receipt.totalCents) }}</dd>
                </div>
              </dl>

              <dl class="receipt-block receipt-payments" aria-label="Zahlung">
                <div v-if="receipt.cashCents !== 0 || receipt.cardCents === 0" class="receipt-pay-cash">
                  <dt>{{ receipt.isReversal ? 'Bar ausgezahlt' : 'Bar' }}</dt>
                  <dd>{{ formatEuro(receipt.cashCents) }}</dd>
                </div>
                <div v-if="receipt.tipCents" class="receipt-tip">
                  <dt>Bartrinkgeld</dt><dd>{{ formatEuro(receipt.tipCents) }}</dd>
                </div>
                <div v-if="receipt.tipCents">
                  <dt>{{ receipt.isReversal ? 'Bar zurück inkl. Trinkgeld' : 'Bar inkl. Trinkgeld' }}</dt>
                  <dd>{{ formatEuro(receipt.cashCents + receipt.tipCents) }}</dd>
                </div>
                <div v-if="receipt.cardCents !== 0" class="receipt-pay-card">
                  <dt>{{ receipt.isReversal ? 'Karte (Erstattung am Terminal)' : 'Karte/Bankomat' }}</dt>
                  <dd>{{ formatEuro(receipt.cardCents) }}</dd>
                </div>
                <template v-if="!receipt.isReversal && receipt.cashCents > 0">
                  <div class="receipt-tendered">
                    <dt>Gegeben</dt>
                    <dd>{{ formatEuro(receipt.tenderedCents) }}</dd>
                  </div>
                  <div class="receipt-change">
                    <dt>Rückgeld</dt>
                    <dd>{{ formatEuro(receipt.changeCents) }}</dd>
                  </div>
                </template>
              </dl>

              <p v-if="receipt.isReversal && receipt.cardCents" class="receipt-small receipt-block">
                {{ receipt.payments.some(p => p.method === 'card' && !p.confirmed)
                  ? 'Kartenerstattung noch nicht bestätigt.' : 'Kartenerstattung bestätigt.' }}
              </p>
              <table v-if="receipt.vatBreakdown.length" class="receipt-block receipt-vat">
                <caption>Umsatzsteuer</caption>
                <thead>
                  <tr><th scope="col">Satz</th><th scope="col">Netto</th><th scope="col">USt</th><th scope="col">Brutto</th></tr>
                </thead>
                <tbody>
                  <tr v-for="group in receipt.vatBreakdown" :key="group.vatRate" :data-rate="group.vatRate">
                    <th scope="row">{{ formatVatRate(group.vatRate) }}</th>
                    <td>{{ formatEuro(group.netCents) }}</td>
                    <td>{{ formatEuro(group.vatCents) }}</td>
                    <td>{{ formatEuro(group.grossCents) }}</td>
                  </tr>
                </tbody>
              </table>

              <p v-if="receipt.orderNote" class="receipt-small receipt-block">Notiz: <bdi>{{ receipt.orderNote }}</bdi></p>
              <p v-if="receipt.isCopy" class="receipt-copy">KOPIE</p>
              <p class="receipt-demo receipt-demo--footer">DEMO – KEIN FISKALBELEG</p>
              <p class="receipt-small receipt-center">Vielen Dank für Ihren Besuch!</p>
            </template>
          </article>
        </div>

        <footer class="receipt-dialog-actions receipt-screen-only">
          <p v-if="printError" class="receipt-error" role="alert">{{ printError }}</p>
          <button type="button" class="receipt-secondary" @click="close">Schließen</button>
          <button type="button" class="receipt-primary receipt-print-button" @click="print">
            <Printer :size="19" aria-hidden="true" />
            {{ kitchen ? (reprint ? 'Nachdruck drucken' : 'Küchenbon drucken') : reprint ? 'Kopie drucken' : 'Beleg drucken' }}
          </button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.receipt-backdrop {
  position: fixed;
  inset: 0;
  z-index: 80;
  display: grid;
  place-items: center;
  padding: 12px;
  background: rgb(18 40 64 / .55);
}
.receipt-dialog {
  width: min(560px, 100%);
  max-height: calc(100dvh - 24px);
  overflow: hidden;
  display: flex;
  flex-direction: column;
  border-radius: 18px;
  background: white;
  color: #122840;
  box-shadow: 0 20px 60px rgb(18 40 64 / .32);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
  outline: none;
}
.receipt-dialog * { box-sizing: border-box; }
.receipt-dialog :is(h2, p, dl, dd, ul) { margin: 0; }
.receipt-dialog-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 16px 20px 12px;
  border-bottom: 1px solid #dde4ed;
}
.receipt-head-title { display: flex; align-items: center; gap: 10px; min-width: 0; }
.receipt-head-title svg { color: #175cd3; }
.receipt-eyebrow {
  color: #53687f;
  font-size: .8rem;
  font-weight: 750;
  letter-spacing: .04em;
  text-transform: uppercase;
}
h2 { font-size: 1.25rem; letter-spacing: -.03em; }
button { font: inherit; color: inherit; cursor: pointer; touch-action: manipulation; }
button:focus-visible { outline: 3px solid #175cd3; outline-offset: 2px; }
.receipt-icon-button {
  display: grid;
  place-items: center;
  min-width: 46px;
  min-height: 46px;
  border: 1px solid #d5e0ed;
  border-radius: 12px;
  background: #f5f8fc;
}
.receipt-preview {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 18px;
  background: #eef2f7;
}
.receipt-paper {
  width: min(340px, 100%);
  min-width: 0;
  /* Lange Namen ohne Leerzeichen dürfen nie über den Papierrand ragen. */
  overflow-wrap: anywhere;
  word-break: normal;
  margin: 0 auto;
  padding: 16px 16px 20px;
  border-radius: 4px;
  background: white;
  box-shadow: 0 2px 10px rgb(18 40 64 / .14);
  color: #111;
  font-size: 13.5px;
  line-height: 1.38;
}
.receipt-paper p,
.receipt-paper dl,
.receipt-paper ul { margin: 0; }
.receipt-center { text-align: center; }
.receipt-block { padding: 8px 0; border-bottom: 1px dashed #9aa6b4; }
.receipt-small { font-size: 12px; color: #333; }
.receipt-demo {
  padding: 5px 4px;
  border: 2px solid #111;
  font-weight: 800;
  text-align: center;
  letter-spacing: .02em;
}
.receipt-demo--footer { margin-top: 10px !important; }
.receipt-copy {
  margin-top: 6px !important;
  padding: 3px;
  background: #111;
  color: white;
  font-size: 18px;
  font-weight: 800;
  letter-spacing: .3em;
  text-align: center;
}
.receipt-business { font-size: 17px; font-weight: 800; }
.receipt-paper :is(p, dt, dd, span, bdi, strong, li) { min-width: 0; overflow-wrap: anywhere; }
.receipt-address { white-space: pre-line; }
.receipt-meta div,
.receipt-sums div,
.receipt-payments div,
.receipt-row {
  display: flex;
  justify-content: space-between;
  gap: 10px;
}
.receipt-meta dt,
.receipt-payments dt { color: #333; }
.receipt-meta dd,
.receipt-payments dd,
.receipt-sums dd,
.receipt-amount { flex: none; font-weight: 700; white-space: nowrap; }
.receipt-meta dt,
.receipt-payments dt,
.receipt-sums dt,
.receipt-row > span:first-child { flex: 1 1 auto; }
.receipt-reason { flex-direction: column; gap: 0 !important; }
.receipt-reason dd { font-weight: 600; white-space: normal; overflow-wrap: anywhere; }
.receipt-flag {
  margin-top: 8px !important;
  padding: 4px;
  border: 1px solid #111;
  font-weight: 800;
  text-align: center;
}
.receipt-lines {
  list-style: none;
  padding: 4px 0;
  border-bottom: 1px dashed #9aa6b4;
}
.receipt-line { padding: 5px 0; break-inside: avoid; page-break-inside: avoid; }
.receipt-row > span { overflow-wrap: anywhere; }
.receipt-extra { padding-left: 10px; overflow-wrap: anywhere; }
.receipt-total { font-size: 17px; font-weight: 800; padding-top: 4px; }
.receipt-vat {
  width: 100%;
  border-collapse: collapse;
  font-size: 12px;
}
.receipt-vat caption { text-align: left; font-weight: 700; padding-bottom: 3px; }
.receipt-vat :is(th, td) { padding: 1px 0; text-align: right; font-weight: 500; }
.receipt-vat :is(th, td):first-child { text-align: left; }
.receipt-vat thead th { font-weight: 700; }
.receipt-kind { font-weight: 800; letter-spacing: .12em; margin-top: 6px !important; }
.receipt-big-number { font-size: 30px; font-weight: 800; line-height: 1.1; }
.receipt-kitchen-lines { font-size: 17px; }
.receipt-kitchen-item { display: flex; gap: 8px; font-weight: 700; }
.receipt-kitchen-item bdi { flex: 1 1 auto; }
.receipt-qty { flex: none; min-width: 2.4em; }
.receipt-kitchen-extra { padding-left: 2.9em; font-size: 15px; font-weight: 600; }
.receipt-kitchen-reprint { margin: 6px 0 2px !important; }
.receipt-reprint-hint { font-weight: 700; }
.receipt-kitchen-note {
  margin-top: 3px !important;
  padding: 3px 6px;
  border-left: 4px solid #111;
  font-size: 15px;
  font-weight: 700;
  overflow-wrap: anywhere;
}
.receipt-order-note { margin: 6px 0 !important; border-bottom: none; }
.receipt-dialog-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  align-items: center;
  gap: 8px;
  padding: 12px 20px 16px;
  border-top: 1px solid #dde4ed;
}
.receipt-error {
  flex: 1 1 100%;
  padding: 9px 11px;
  border-radius: 10px;
  background: #ffebeb;
  color: #942627;
  font-weight: 600;
}
.receipt-secondary,
.receipt-primary {
  display: inline-flex;
  align-items: center;
  gap: 7px;
  min-height: 52px;
  padding: 0 18px;
  border-radius: 12px;
  font-weight: 750;
  font-size: 1rem;
}
.receipt-secondary { border: 1px solid #cfdbea; background: white; }
.receipt-primary { border: none; background: #175cd3; color: white; }
</style>

<style>
/* Isolierter Druckbereich: nur der geöffnete Beleg, auf 80-mm-Thermopapier. */
@media print {
  @page { size: auto; margin: 0; }
  html, body { background: white !important; }
  body > :not(.receipt-print-host) { display: none !important; }
  .receipt-print-host.receipt-backdrop {
    position: static !important;
    display: block !important;
    padding: 0 !important;
    background: none !important;
  }
  .receipt-print-host .receipt-dialog {
    width: min(80mm, 100%) !important;
    max-height: none !important;
    overflow: visible !important;
    border-radius: 0 !important;
    box-shadow: none !important;
  }
  .receipt-print-host .receipt-screen-only { display: none !important; }
  .receipt-print-host .receipt-preview {
    overflow: visible !important;
    padding: 0 !important;
    background: none !important;
  }
  .receipt-print-host .receipt-paper {
    width: min(80mm, 100%) !important;
    margin: 0 !important;
    padding: 3mm 4mm 6mm !important;
    border-radius: 0 !important;
    box-shadow: none !important;
    max-width: 80mm !important;
    color: black !important;
    font-size: 11pt;
    overflow-wrap: anywhere !important;
    -webkit-print-color-adjust: exact;
    print-color-adjust: exact;
  }
  .receipt-print-host .receipt-copy { color: black !important; background: white !important; border: 2px solid black; }
  .receipt-print-host .receipt-line,
  .receipt-print-host .receipt-sums,
  .receipt-print-host .receipt-payments,
  .receipt-print-host .receipt-vat { break-inside: avoid; page-break-inside: avoid; }
}
</style>
