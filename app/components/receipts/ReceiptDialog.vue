<script setup lang="ts">
import { foreignText } from '../../domain/currency'
import { ChefHat, Printer, ReceiptText, TriangleAlert, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { formatEuro } from '../../domain/register'
import type { SaleRecord } from '../register/types'
import { providerLabels } from '../payments/types'
import FiscalBlock from './FiscalBlock.vue'
import { checkFiscalReceipt, FISCAL_KIND_LABELS, saleFiscalKinds } from './fiscalCode'
import { fiscalQrMatrix } from './fiscalQr'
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

/** Fiskalbeleg aus dem Backend; fehlt er, ist es ein Demo-Altbeleg. */
const fiscal = computed(() => props.sale.fiscal ?? null)
const fiscalCheck = computed(() => fiscal.value
  ? checkFiscalReceipt(fiscal.value, { kinds: saleFiscalKinds(props.sale.isReversal === true), totalCents: props.sale.totalCents })
  : null)
/** QR-Matrix ausschließlich aus den unveränderten gespeicherten Nutzdaten. */
const qrMatrix = computed(() => fiscal.value && fiscalCheck.value?.ok && !kitchen.value
  ? fiscalQrMatrix(fiscal.value.qrPayload)
  : null)
/** Gründe, warum der Kundenbeleg nicht gedruckt werden darf. Küchenbons haben keinen Fiskalteil. */
const blockedReasons = computed(() => {
  if (!fiscal.value || kitchen.value) return []
  const check = fiscalCheck.value
  if (check && !check.ok) return check.problems
  return qrMatrix.value ? [] : ['QR-Code konnte nicht erzeugt werden.']
})
const blocked = computed(() => blockedReasons.value.length > 0)

const title = computed(() => {
  if (kitchen.value) {
    return `Küchenbon Nr. ${receipt.value.receiptNumber}${reprint.value ? ' – Nachdruck' : ''}`
  }
  if (fiscal.value && !blocked.value) {
    return `${FISCAL_KIND_LABELS[fiscal.value.kind]} Nr. ${receiptText(fiscal.value.receiptId)}`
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

/**
 * Ausdruck nach dem Systemdruckdialog: Der Dialog meldet nicht, ob Papier
 * tatsächlich bedruckt wurde. Deshalb fragt die Kasse nach und meldet ein
 * gedrucktes Original erst nach ausdrücklicher Bestätigung.
 */
const printState = ref<'idle' | 'check' | 'failed'>('idle')

/** Gemeinsamer Hinweis nach Druckabbruch: Wiederholen druckt nur, es bucht nichts. */
const RETRY_HINT = 'Drucker prüfen (eingeschaltet, Papier, Verbindung), im Druckdialog den Bondrucker wählen '
  + 'und die Warteschlange prüfen. Erneut drucken bucht nichts neu.'

const printedName = computed(() => kitchen.value ? 'Küchenbon' : reprint.value ? 'Kopie' : 'Beleg')

/** Druckt nur die Vorschau. Es wird nichts gebucht und kein Verkauf geändert. */
function print(): void {
  printError.value = ''
  if (blocked.value) return
  if (typeof window.print !== 'function') {
    printState.value = 'failed'
    printError.value = 'Druckfunktion auf diesem Gerät nicht verfügbar. Der Verkauf ist gespeichert und wird nicht erneut gebucht. '
      + 'Drucker und Druckertreiber prüfen und den Beleg später über „Verlauf“ als Kopie nachdrucken.'
    return
  }
  try {
    window.print()
    printState.value = 'check'
  } catch {
    printState.value = 'failed'
    printError.value = 'Drucken ist auf diesem Gerät gerade nicht möglich. Der Verkauf ist gespeichert. '
      + RETRY_HINT
  }
}

/** Nur eine ausdrückliche Bestätigung zählt als gedrucktes Original. */
function confirmPrinted(): void {
  if (printState.value !== 'check') return
  printState.value = 'idle'
  if (props.mode === 'original') emit('printed')
}

function notPrinted(): void {
  if (printState.value !== 'check') return
  printState.value = 'failed'
  printError.value = 'Kein vollständiger Ausdruck. Der Verkauf ist gespeichert. ' + RETRY_HINT
}

function close(): void {
  // Erst die Druckfrage beantworten: sonst bliebe unklar, ob ein Original ausgegeben wurde.
  if (printState.value === 'check') return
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
          <button type="button" class="receipt-icon-button" aria-label="Beleg schließen" :disabled="printState === 'check'" @click="close">
            <X :size="22" />
          </button>
        </header>

        <div class="receipt-preview">
          <div v-if="blocked" class="receipt-blocked receipt-screen-only" role="alert">
            <TriangleAlert :size="22" aria-hidden="true" />
            <div>
              <strong>Beleg kann nicht gedruckt werden</strong>
              <p>Die gespeicherten Fiskaldaten sind unvollständig oder widersprüchlich. Ein Ausdruck wäre kein gültiger Beleg.</p>
              <ul><li v-for="reason in blockedReasons" :key="reason">{{ reason }}</li></ul>
              <p>Bitte RKSV-Status und Datenerfassungsprotokoll prüfen.</p>
            </div>
          </div>
          <article
            v-else
            class="receipt-paper"
            :class="{ 'receipt-paper--kitchen': kitchen, 'receipt-paper--reversal': receipt.isReversal }"
            :data-mode="mode"
            aria-label="Belegvorschau"
          >
            <p v-if="!fiscal" class="receipt-demo" role="note">DEMO – KEIN FISKALBELEG</p>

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
                  <strong v-if="line.bundleName">{{ line.bundleName }}</strong>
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
              <p v-if="fiscal" class="receipt-small receipt-center receipt-kitchen-hint">Kein Kundenbeleg</p>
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
                <p v-if="registerId && !fiscal" class="receipt-small">Kasse: {{ registerId }}</p>
              </header>

              <FiscalBlock v-if="fiscal && qrMatrix" :fiscal="fiscal" :matrix="qrMatrix" part="meta" />

              <p v-if="sale.employeeName" class="receipt-small" style="overflow-wrap: anywhere">Bediener: {{ sale.employeeName }}</p>
              <dl class="receipt-block receipt-meta">
                <div>
                  <dt>{{ fiscal ? 'Vorgang Nr.' : receipt.isReversal ? 'Stornobeleg Nr.' : 'Beleg Nr.' }}</dt>
                  <dd class="receipt-number">{{ receipt.receiptNumber }}</dd>
                </div>
                <div v-if="!fiscal">
                  <dt>Datum</dt>
                  <dd>{{ receipt.issuedAt }}</dd>
                </div>
                <template v-if="receipt.isReversal">
                  <div>
                    <dt>{{ fiscal ? 'Storno zu Vorgang Nr.' : 'Storno zu Beleg Nr.' }}</dt>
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
                  <strong v-if="line.bundleName">{{ line.bundleName }}</strong>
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
                  <dt>{{ receipt.isReversal ? (sale.terminal && !sale.terminal.manualRefund ? 'Karte (Erstattung)' : 'Karte (Erstattung am Terminal)') : 'Karte/Bankomat' }}</dt>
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

              <template v-for="payment in sale.payments" :key="payment.method">
                <p v-if="payment.foreign" class="receipt-small">{{ foreignText(payment.foreign) }}</p>
              </template>
              <p v-if="sale.terminal && receipt.cardCents" class="receipt-small receipt-block">
                {{ providerLabels[sale.terminal.provider] }}
                <span v-if="sale.terminal.reference"> · Ref. {{ receiptText(sale.terminal.reference) }}</span>
              </p>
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
              <FiscalBlock v-if="fiscal && qrMatrix" :fiscal="fiscal" :matrix="qrMatrix" part="code" />
              <p v-if="receipt.isCopy" class="receipt-copy">KOPIE</p>
              <p v-if="!fiscal" class="receipt-demo receipt-demo--footer">DEMO – KEIN FISKALBELEG</p>
              <p class="receipt-small receipt-center">Vielen Dank für Ihren Besuch!</p>
            </template>
          </article>
        </div>

        <footer class="receipt-dialog-actions receipt-screen-only">
          <p v-if="printError" class="receipt-error" role="alert">{{ printError }}</p>
          <template v-if="printState === 'check'">
            <p class="receipt-print-check" role="status">
              Liegt {{ printedName === 'Kopie' ? 'die Kopie' : `der ${printedName}` }} vollständig und lesbar im Drucker?
              <small>Druckdialog abgebrochen, falscher Drucker oder kein Papier? Dann „Nicht gedruckt“ tippen.</small>
            </p>
            <button type="button" class="receipt-secondary receipt-not-printed" @click="notPrinted">Nicht gedruckt</button>
            <button type="button" class="receipt-primary receipt-printed-button" @click="confirmPrinted">Ausdruck vollständig</button>
          </template>
          <template v-else>
            <button type="button" class="receipt-secondary" @click="close">Schließen</button>
            <button type="button" class="receipt-primary receipt-print-button" :disabled="blocked" @click="print">
              <Printer :size="19" aria-hidden="true" />
              {{ printState === 'failed' ? 'Erneut drucken'
                : kitchen ? (reprint ? 'Nachdruck drucken' : 'Küchenbon drucken') : reprint ? 'Kopie drucken' : 'Beleg drucken' }}
            </button>
          </template>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped src="./receipt.css"></style>
<style scoped>
.receipt-print-check {
  flex: 1 1 100%;
  margin: 0;
  padding: 9px 11px;
  border-radius: 10px;
  background: #fff1d6;
  color: #784309;
  font-weight: 650;
}
.receipt-print-check small {
  display: block;
  margin-top: 2px;
  font-weight: 500;
}
</style>
<style src="./receipt-print.css"></style>
