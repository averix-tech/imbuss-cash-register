<script setup lang="ts">
import {
  AlertTriangle,
  Banknote,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Clock3,
  ChefHat,
  CreditCard,
  History,
  Printer,
  RotateCcw,
  Search,
  StickyNote,
  Undo2,
  X,
} from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  calculateLineTotalCents,
  formatEuro,
  MAX_NOTE_LENGTH,
  type Payment,
} from '../../domain/register'
import { trimVisibleText } from '../../domain/visibleText'
import { automaticRefund, providerLabels } from '../payments/types'
import { viennaDate } from '../operations/operations'
import { centsToEuroInput, parseEuroToCents } from './euro'
import { formatViennaTime } from './history'
import { normalizeReceiptReference, type HistorySearch, type ReceiptRequest } from '../receipts/receipt'
import type { SaleHistoryEntry, StornoPayload } from './types'

const props = defineProps<{
  sales: readonly SaleHistoryEntry[]
  busy?: boolean
  error?: string
  hasMore?: boolean
  hasPrevious?: boolean
  shiftClosed?: boolean
  operatorRequired?: boolean
  commissioned?: boolean
  closed?: boolean
  filters?: HistorySearch
  searchNumber?: string
  searchDate?: string
}>()

const emit = defineEmits<{
  reverse: [payload: StornoPayload]
  checkRefund: [reversalSaleId: number]
  confirmRefund: [reversalSaleId: number]
  nextPage: []
  previousPage: []
  search: [query: HistorySearch]
  receipt: [request: ReceiptRequest]
  close: []
}>()

const numberInput = ref(props.searchNumber ?? '')
const dateInput = ref(props.searchDate ?? '')
const amount = ref('')
const from = ref('')
const to = ref('')
watch(() => props.filters, filters => {
  amount.value = filters?.amountCents === undefined ? '' : centsToEuroInput(filters.amountCents)
  from.value = filters?.timeFrom ?? ''
  to.value = filters?.timeTo ?? ''
}, { immediate: true })

function defaultDate() {
  if ((from.value || to.value) && !dateInput.value) dateInput.value = viennaDate()
}
const searchError = ref('')
const searchActive = computed(() => !!(props.searchNumber || props.searchDate || props.filters?.amountCents !== undefined))

watch(() => [props.searchNumber, props.searchDate] as const, ([number, date]) => {
  numberInput.value = number ?? ''
  dateInput.value = date ?? ''
  searchError.value = ''
})

function validDate(value: string): boolean {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value)
  if (!match) return false
  const [year, month, day] = [Number(match[1]), Number(match[2]), Number(match[3])]
  const date = new Date(Date.UTC(year, month - 1, day))
  return date.getUTCFullYear() === year && date.getUTCMonth() === month - 1 && date.getUTCDate() === day
}

function submitSearch(): void {
  if (locked.value) return
  const number = normalizeReceiptReference(numberInput.value)
  defaultDate()
  const date = dateInput.value.trim()
  const amountCents = parseEuroToCents(amount.value)
  if (amount.value && amountCents === null) {
    searchError.value = 'Bitte einen gültigen Betrag eingeben.'
    return
  }
  if (from.value && to.value && from.value > to.value) {
    searchError.value = 'Endzeit liegt vor der Anfangszeit.'
    return
  }
  if (number === null) {
    searchError.value = 'Belegnummer bitte als positive Zahl oder als Referenz wie V-12 oder S-13 eingeben.'
    return
  }
  if (date && !validDate(date)) {
    searchError.value = 'Datum bitte im Format JJJJ-MM-TT wählen.'
    return
  }
  searchError.value = ''
  const prefix = props.commissioned && /^([vs])\s*-/.exec(numberInput.value.trim().toLowerCase())
  const reference = prefix ? prefix[1]!.toUpperCase() + '-' + number : number
  numberInput.value = reference
  emit('search', { number: reference, date, amountCents: amountCents ?? undefined,
    timeFrom: from.value || undefined, timeTo: to.value || undefined })
}

function resetSearch(): void {
  if (locked.value) return
  numberInput.value = ''
  dateInput.value = amount.value = from.value = to.value = ''
  searchError.value = ''
  emit('search', { number: '', date: '' })
}

function requestReceipt(saleId: number, mode: ReceiptRequest['mode']): void {
  if (locked.value) return
  emit('receipt', { saleId, mode })
}

const dialog = ref<HTMLElement>()
const reasonInput = ref<HTMLTextAreaElement>()
const pendingSaleId = ref<number | null>(null)
const reason = ref('')
const submitted = ref(false)
const localError = ref('')
const pendingRefundSaleId = ref<number | null>(null)
const refundChecked = ref(false)
const refundSubmitted = ref(false)

const locked = computed(() => props.busy === true || submitted.value || refundSubmitted.value)
const pendingSale = computed(() =>
  pendingSaleId.value === null
    ? undefined
    : props.sales.find(sale => sale.saleId === pendingSaleId.value),
)
const pendingRefundSale = computed(() =>
  pendingRefundSaleId.value === null
    ? undefined
    : props.sales.find(sale => sale.reversal?.saleId === pendingRefundSaleId.value),
)
const reasonControl = computed(() => Array.from(reason.value).some(c =>
  /\p{Cc}/u.test(c) && !'\r\n\t'.includes(c),
))
const reasonValid = computed(() => !reasonControl.value && trimVisibleText(reason.value) !== null)
function displayName(name: string) {
  return name.replace(/\p{Bidi_Control}/gu, '')
}
const overlayOpen = computed(() => !!pendingSale.value || !!pendingRefundSale.value)

/** Tatsächlich verbuchte Anteile je Zahlungsart, immer aus amountCents (nie tenderedCents). */
function paymentShares(payments: readonly Payment[]): { cashCents: number, cardCents: number } {
  let cashCents = 0
  let cardCents = 0
  for (const payment of payments) {
    if (payment.method === 'cash') cashCents += payment.amountCents + (payment.tipCents ?? 0)
    else if (payment.method === 'card') cardCents += payment.amountCents
  }
  return { cashCents, cardCents }
}

const pendingShares = computed(() =>
  pendingSale.value ? paymentShares(pendingSale.value.payments) : { cashCents: 0, cardCents: 0 },
)

function refundOpen(sale: SaleHistoryEntry): boolean {
  return !!sale.reversal && sale.reversal.cardRefundCents > 0 && !sale.reversal.cardRefundConfirmed
}

function refundDone(sale: SaleHistoryEntry): boolean {
  return !!sale.reversal && sale.reversal.cardRefundCents > 0 && sale.reversal.cardRefundConfirmed
}

function resetStorno(): void {
  pendingSaleId.value = null
  reason.value = ''
  submitted.value = false
  localError.value = ''
}

function resetRefund(): void {
  pendingRefundSaleId.value = null
  refundChecked.value = false
  refundSubmitted.value = false
}

function historicDemo(sale: SaleHistoryEntry): boolean {
  return !!props.commissioned && !sale.fiscal
}
function saleLabel(sale: SaleHistoryEntry): string {
  if (!props.commissioned) return 'Verkauf Nr. ' + sale.saleId
  return (sale.fiscal ? 'Beleg Nr. ' + sale.fiscal.receiptId : 'DEMO') + ' · Vorgang V-' + sale.saleId
}
function openStorno(sale: SaleHistoryEntry): void {
  if (locked.value || historicDemo(sale) || props.closed || sale.reversed || props.shiftClosed || props.operatorRequired) return
  pendingSaleId.value = sale.saleId
  reason.value = ''
  submitted.value = false
  localError.value = ''
  nextTick(() => reasonInput.value?.focus())
}

function cancelStorno(): void {
  if (props.busy) return
  resetStorno()
}

function confirmStorno(): void {
  if (locked.value || reasonControl.value || pendingSaleId.value === null || !pendingSale.value || historicDemo(pendingSale.value) || props.closed) return
  const trimmed = trimVisibleText(reason.value)
  if (trimmed === null) {
    localError.value = 'Bitte geben Sie einen sichtbaren Stornogrund an.'
    return
  }
  if (trimmed.length > MAX_NOTE_LENGTH) {
    localError.value = `Stornogrund darf höchstens ${MAX_NOTE_LENGTH} Zeichen lang sein.`
    return
  }
  localError.value = ''
  submitted.value = true
  emit('reverse', { saleId: pendingSaleId.value, reason: trimmed })
}

function openRefund(sale: SaleHistoryEntry): void {
  if (locked.value || !refundOpen(sale) || !sale.reversal) return
  pendingRefundSaleId.value = sale.reversal.saleId
  refundChecked.value = false
  refundSubmitted.value = false
}

function cancelRefund(): void {
  if (props.busy) return
  resetRefund()
}

function confirmRefund(): void {
  if (locked.value || !refundChecked.value || pendingRefundSaleId.value === null) return
  refundSubmitted.value = true
  emit('confirmRefund', pendingRefundSaleId.value)
}

function goNext(): void {
  if (locked.value || !props.hasMore) return
  emit('nextPage')
}

function goPrevious(): void {
  if (locked.value || !props.hasPrevious) return
  emit('previousPage')
}

function close(): void {
  if (locked.value) return
  emit('close')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.stopPropagation()
  if (pendingSaleId.value !== null) {
    cancelStorno()
  } else if (pendingRefundSaleId.value !== null) {
    cancelRefund()
  } else {
    close()
  }
}

watch(reason, () => {
  submitted.value = false
  localError.value = ''
})

watch(() => props.sales, () => {
  if (pendingSaleId.value !== null) {
    const sale = props.sales.find(entry => entry.saleId === pendingSaleId.value)
    if (!sale || sale.reversed) resetStorno()
  }
  if (pendingRefundSaleId.value !== null) {
    const sale = props.sales.find(entry => entry.reversal?.saleId === pendingRefundSaleId.value)
    if (!sale || !refundOpen(sale)) resetRefund()
  }
})

watch(() => props.busy, (busy, wasBusy) => {
  if (busy) {
    if (pendingSaleId.value !== null) submitted.value = true
    if (pendingRefundSaleId.value !== null) refundSubmitted.value = true
  } else if (wasBusy) {
    submitted.value = false
    refundSubmitted.value = false
  }
})

watch(() => props.error, (error) => {
  if (error) {
    submitted.value = false
    refundSubmitted.value = false
    localError.value = ''
  }
})

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
})
</script>

<template>
  <div class="dialog-backdrop">
    <section
      ref="dialog"
      :inert="overlayOpen"
      class="dialog-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="sales-history-title"
      :aria-busy="busy === true"
      tabindex="-1"
    >
      <header class="dialog-head">
        <div class="head-title">
          <History :size="22" aria-hidden="true" />
          <div>
            <p class="eyebrow">Kasse</p>
            <h2 id="sales-history-title">Verkaufsverlauf</h2>
          </div>
        </div>
        <button
          type="button"
          class="icon-button"
          :disabled="locked"
          aria-label="Dialog schließen"
          @click="close"
        >
          <X :size="22" />
        </button>
      </header>

      <form class="history-search" role="search" aria-label="Verkäufe suchen" @submit.prevent="submitSearch">
        <label class="search-field">
          <span>{{ commissioned ? 'Fiskalbeleg / Vorgang' : 'Beleg-Nr.' }}</span>
          <input
            v-model="numberInput"
            class="search-number"
            type="text"
            autocomplete="off"
            autocapitalize="characters"
            spellcheck="false"
            maxlength="20"
            :placeholder="commissioned ? '42, V-12 oder S-13' : 'z. B. 42 oder V-42'"
            :disabled="locked"
          >
        </label>
        <label class="search-field">
          <span>Datum</span>
          <input v-model="dateInput" class="search-date" type="date" :disabled="locked">
        </label>
        <label class="search-field">Von
          <input v-model="from" class="search-from" type="time" :disabled="locked" @input="defaultDate">
        </label>
        <label class="search-field">Bis
          <input v-model="to" class="search-to" type="time" :disabled="locked" @input="defaultDate">
        </label>
        <label class="search-field">Betrag (€)
          <input v-model="amount" class="search-amount" inputmode="decimal" :disabled="locked">
        </label>
        <button type="submit" class="primary-button search-submit" :disabled="locked">
          <Search :size="18" aria-hidden="true" /> Suchen
        </button>
        <button
          type="button"
          class="search-reset"
          :disabled="locked || (!searchActive && !numberInput && !dateInput && !amount && !from && !to)"
          @click="resetSearch"
        >
          <RotateCcw :size="17" aria-hidden="true" /> Zurücksetzen
        </button>
        <p v-if="commissioned" class="search-active">Nur Ziffern suchen die gedruckte Belegnummer. Vorgangsnummern mit V- oder S- eingeben.</p>
        <p v-if="searchError" class="notice notice--error search-error" role="alert">{{ searchError }}</p>
        <p v-else-if="searchActive" class="search-active" role="status">
          Gefiltert<template v-if="filters?.amountCents !== undefined"> · {{ formatEuro(filters.amountCents) }}</template>
          <template v-if="filters?.timeFrom || filters?.timeTo"> · {{ filters.timeFrom || '00:00' }}–{{ filters.timeTo || '23:59' }}</template>
          <template v-if="searchNumber"> · {{ commissioned && /^[VS]-/.test(searchNumber) ? 'Vorgang' : 'Beleg-Nr.' }} {{ searchNumber }}</template><template v-if="searchDate"> · Datum {{ searchDate.split('-').reverse().join('.') }}</template>
        </p>
      </form>

      <div class="dialog-body">
        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>
        <p v-if="operatorRequired" class="notice notice--warning">Für ein Storno zuerst einen Bediener wählen.</p>
        <p v-if="shiftClosed && !closed && sales.length" class="notice notice--warning">
          Vor einem Storno bitte unter „Schicht“ eine Schicht eröffnen.
        </p>
        <p v-if="sales.length === 0" class="empty-list">
          {{ searchActive ? 'Keine Verkäufe für diese Suche gefunden.' : 'Noch keine abgeschlossenen Verkäufe vorhanden.' }}
        </p>
        <div v-else class="sales-list">
          <article
            v-for="sale in sales"
            :key="sale.saleId"
            class="sale-card"
            :class="{ 'sale-card--reversed': sale.reversed }"
            :data-sale-id="sale.saleId"
          >
            <header class="sale-head">
              <div>
                <h3>{{ saleLabel(sale) }}</h3>
                <p v-if="sale.employeeName" class="sale-time">Bediener: {{ sale.employeeName }}</p>
                <p v-if="sale.timestamp" class="sale-time">
                  <Clock3 :size="14" aria-hidden="true" /> {{ sale.timestamp }}
                </p>
              </div>
              <div class="sale-head-right">
                <span v-if="sale.reversed" class="badge-reversed">Storniert</span>
                <strong class="sale-total">{{ formatEuro(sale.totalCents) }}</strong>
              </div>
            </header>

            <ul class="sale-lines" aria-label="Verkaufspositionen">
              <li v-for="line in sale.lines" :key="line.lineId">
                <div class="sale-line-row">
                  <span>{{ line.quantity }}× <bdi>{{ displayName(line.name) }}</bdi></span>
                  <strong>{{ formatEuro(calculateLineTotalCents(line)) }}</strong>
                </div>
                <span v-if="line.extras.length > 0" class="sale-line-detail">
                  Extras:
                  <template v-for="(extra, index) in line.extras" :key="extra.id">
                    {{ index ? ', ' : '' }}<bdi>{{ displayName(extra.name) }}</bdi> <bdi dir="ltr">({{ extra.priceCents === 0 ? 'kostenlos' : formatEuro(extra.priceCents) }})</bdi>
                  </template>
                </span>
                <span v-if="line.note.trim()" class="sale-line-detail">
                  Notiz: {{ line.note }}
                </span>
              </li>
            </ul>

            <p v-if="sale.note && sale.note.trim()" class="sale-extra">
              <StickyNote :size="15" aria-hidden="true" /> Bestellnotiz: {{ sale.note }}
            </p>
            <p v-if="(sale.discountCents ?? 0) > 0" class="sale-extra">
              Rabatt: - {{ formatEuro(sale.discountCents ?? 0) }}
            </p>

            <section class="payment-details" aria-label="Zahlungsdetails">
              <h4>Zahlung</h4>
              <p v-if="sale.payments.length === 0" class="muted">
                Keine Zahlungsdetails gespeichert.
              </p>
              <ul v-else>
                <li v-for="(payment, index) in sale.payments" :key="index">
                  <component
                    :is="payment.method === 'cash' ? Banknote : CreditCard"
                    :size="16"
                    aria-hidden="true"
                  />
                  <span v-if="payment.method === 'cash'">
                    Bar: {{ formatEuro(payment.amountCents) }} · gegeben
                    {{ formatEuro(payment.tenderedCents) }}
                    <template v-if="payment.tipCents"> · Trinkgeld {{ formatEuro(payment.tipCents) }}</template>
                    <template v-if="payment.tenderedCents > payment.amountCents">
                      · Rückgeld {{ formatEuro(payment.tenderedCents - payment.amountCents - (payment.tipCents ?? 0)) }}
                    </template>
                  </span>
                  <span v-else>
                    Karte: {{ formatEuro(payment.amountCents) }} ·
                    {{ payment.confirmed ? 'am Terminal bestätigt' : 'nicht bestätigt' }}
                    <template v-if="sale.terminal"> · {{ providerLabels[sale.terminal.provider] }} {{ sale.terminal.reference }}</template>
                  </span>
                </li>
              </ul>
            </section>

            <p v-for="group in sale.vatBreakdown" :key="group.vatRate" class="sale-extra">
              {{ group.vatRate.toLocaleString('de-AT') }} % USt · {{ formatEuro(group.vatCents) }} in {{ formatEuro(group.grossCents) }} brutto
            </p>
            <div v-if="sale.reversed" class="reversal-info" role="note">
              <p v-if="sale.reversal">
                <template v-if="commissioned">Storno · Vorgang S-{{ sale.reversal.saleId }}<template v-if="sale.reversal.fiscalNumber"> · Beleg Nr. {{ sale.reversal.fiscalNumber }}</template></template>
                <template v-else>Storno Nr. {{ sale.reversal.saleId }}</template> · {{ formatViennaTime(sale.reversal.createdAt) }}
                · {{ formatEuro(sale.reversal.totalCents) }}
              </p>
              <p>{{ sale.reversalReason ? `Grund: ${sale.reversalReason}` : 'Kein Grund gespeichert.' }}</p>
              <p v-if="sale.reversal && refundOpen(sale)" class="refund-state refund-state--open">
                <AlertTriangle :size="15" aria-hidden="true" />
                Kartenerstattung offen: {{ formatEuro(sale.reversal.cardRefundCents) }}
                <template v-if="automaticRefund(sale.terminal)"> · {{ sale.terminal?.message || 'Nicht separat erstatten.' }}</template>
                – am Terminal noch nicht bestätigt.
              </p>
              <p v-else-if="sale.reversal && refundDone(sale)" class="refund-state refund-state--done">
                <CheckCircle2 :size="15" aria-hidden="true" />
                Kartenerstattung erledigt: {{ formatEuro(sale.reversal.cardRefundCents) }}
                am Terminal bestätigt.
              </p>
            </div>
            <div class="receipt-actions" role="group" :aria-label="`Belege zu ${saleLabel(sale)}`">
              <button
                type="button"
                class="receipt-button receipt-copy-button"
                :disabled="locked"
                :aria-label="`Kopie von Beleg Nr. ${sale.fiscal?.receiptId ?? sale.saleId} anzeigen`"
                @click="requestReceipt(sale.saleId, 'copy')"
              >
                <Printer :size="17" aria-hidden="true" /> Kopie
              </button>
              <button
                type="button"
                class="receipt-button receipt-kitchen-button"
                :disabled="locked"
                :aria-label="`Küchenbon-Nachdruck zu ${saleLabel(sale)} anzeigen`"
                @click="requestReceipt(sale.saleId, 'kitchen-copy')"
              >
                <ChefHat :size="17" aria-hidden="true" /> Küchenbon
              </button>
              <button
                v-if="sale.reversal"
                type="button"
                class="receipt-button receipt-reversal-button"
                :disabled="locked"
                :aria-label="`Kopie von Stornobeleg Nr. ${sale.reversal.fiscalNumber ?? sale.reversal.saleId} anzeigen`"
                @click="requestReceipt(sale.reversal.saleId, 'copy')"
              >
                <Undo2 :size="17" aria-hidden="true" /> Stornobeleg Nr. {{ sale.reversal.fiscalNumber ?? sale.reversal.saleId }}
              </button>
            </div>

            <footer v-if="sale.reversal && refundOpen(sale) && automaticRefund(sale.terminal)" class="sale-actions">
              <p v-if="sale.terminal?.status === 'refundFailed'" class="notice notice--warning">Erstattung fehlgeschlagen. Beim Anbieter klären.</p>
              <button v-else type="button" class="refund-button" :disabled="locked" @click="emit('checkRefund', sale.reversal.saleId)">
                <CreditCard :size="17" aria-hidden="true" />
                {{ sale.terminal?.status === 'succeeded' ? 'Kartenerstattung anfordern' : 'Erstattung prüfen' }}
              </button>
            </footer>
            <footer v-else-if="sale.reversed && refundOpen(sale)" class="sale-actions">
              <button
                type="button"
                class="refund-button"
                :disabled="locked"
                :aria-label="`Kartenerstattung zu ${saleLabel(sale)} bestätigen`"
                @click="openRefund(sale)"
              >
                <CreditCard :size="17" aria-hidden="true" /> Kartenerstattung bestätigen
              </button>
            </footer>

            <p v-if="historicDemo(sale) && !sale.reversed" class="notice notice--warning">Demoverkauf vor Inbetriebnahme. Ein Storno im RKSV-Betrieb ist nicht möglich.</p>
            <footer v-if="!sale.reversed" class="sale-actions">
              <button
                type="button"
                class="storno-button"
                :disabled="locked || operatorRequired || shiftClosed || closed || historicDemo(sale)"
                :aria-label="`${saleLabel(sale)} stornieren`"
                @click="openStorno(sale)"
              >
                <Undo2 :size="17" aria-hidden="true" /> Stornieren
              </button>
            </footer>
          </article>
        </div>
      </div>

      <footer class="dialog-actions">
        <div v-if="hasPrevious || hasMore" class="pager" role="group" aria-label="Seiten im Verkaufsverlauf">
          <button
            type="button"
            class="secondary-button pager-previous"
            :disabled="locked || !hasPrevious"
            @click="goPrevious"
          >
            <ChevronLeft :size="18" aria-hidden="true" /> Neuere
          </button>
          <button
            type="button"
            class="secondary-button pager-next"
            :disabled="locked || !hasMore"
            @click="goNext"
          >
            Ältere <ChevronRight :size="18" aria-hidden="true" />
          </button>
        </div>
        <button type="button" class="secondary-button" :disabled="locked" @click="close">
          Schließen
        </button>
      </footer>
    </section>

    <div v-if="pendingSale" class="storno-backdrop">
      <section
        class="storno-card"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="storno-title"
        aria-describedby="storno-hint"
        tabindex="-1"
      >
        <div class="storno-head">
          <AlertTriangle :size="24" aria-hidden="true" />
          <h3 id="storno-title">{{ saleLabel(pendingSale) }} stornieren?</h3>
        </div>
        <p id="storno-hint" class="storno-hint">
          Die Stornierung wird als verknüpfte Gegenbuchung gespeichert. Der ursprüngliche
          Verkauf und seine Zahlungshistorie bleiben erhalten.
        </p>
        <dl class="storno-shares" aria-label="Zu erstattende Beträge">
          <div class="storno-share storno-share--cash">
            <dt><Banknote :size="16" aria-hidden="true" /> Bar zurückgeben<template v-if="pendingSale.payments.some(p => p.tipCents)"> inkl. Trinkgeld</template></dt>
            <dd>{{ formatEuro(pendingShares.cashCents) }}</dd>
          </div>
          <div class="storno-share storno-share--card">
            <dt><CreditCard :size="16" aria-hidden="true" /> {{ automaticRefund(pendingSale.terminal) ? 'Karte automatisch erstatten' : 'Karte am Terminal erstatten' }}</dt>
            <dd>{{ formatEuro(pendingShares.cardCents) }}</dd>
          </div>
          <div class="storno-share storno-share--total">
            <dt>Gesamt</dt>
            <dd>{{ formatEuro(pendingSale.totalCents) }}</dd>
          </div>
        </dl>
        <p v-if="pendingShares.cardCents > 0 && automaticRefund(pendingSale.terminal)" class="notice notice--warning storno-card-warning">
          Nach dem Storno fordert die Kasse {{ formatEuro(pendingShares.cardCents) }} beim Anbieter zurück. Status im Verlauf prüfen. Nicht separat erstatten.
        </p>
        <p v-else-if="pendingShares.cardCents > 0" class="notice notice--warning storno-card-warning">
          Die Gegenbuchung allein bestätigt keine Terminalerstattung. Erstatten Sie
          {{ formatEuro(pendingShares.cardCents) }} separat am Kartenterminal und bestätigen Sie
          dies danach im Verlauf.
        </p>

        <label for="storno-reason">Stornogrund (Pflichtfeld)</label>
        <textarea
          id="storno-reason"
          ref="reasonInput"
          v-model="reason"
          :maxlength="MAX_NOTE_LENGTH"
          :disabled="locked"
          rows="3"
          placeholder="z. B. Kunde hat die Bestellung storniert"
        />
        <p v-if="reasonControl" class="notice notice--error" role="alert">Stornogrund enthält ungültige Steuerzeichen.</p>
        <p v-else-if="!reasonValid" class="hint">
          Bitte geben Sie einen Grund für die Stornierung an.
        </p>
        <p v-if="localError" class="notice notice--error" role="alert">{{ localError }}</p>
        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>

        <div class="storno-actions">
          <button
            type="button"
            class="secondary-button cancel-storno"
            :disabled="busy"
            @click="cancelStorno"
          >
            Abbrechen
          </button>
          <button
            type="button"
            class="danger-button confirm-storno"
            :disabled="locked || !reasonValid"
            @click="confirmStorno"
          >
            {{ busy ? 'Wird gespeichert …' : 'Stornierung bestätigen' }}
          </button>
        </div>
      </section>
    </div>

    <div v-if="pendingRefundSale && pendingRefundSale.reversal" class="storno-backdrop">
      <section
        class="storno-card refund-card"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="refund-title"
        aria-describedby="refund-hint"
        tabindex="-1"
      >
        <div class="storno-head refund-head">
          <CreditCard :size="24" aria-hidden="true" />
          <h3 id="refund-title">Kartenerstattung bestätigen</h3>
        </div>
        <p id="refund-hint" class="storno-hint">
          {{ commissioned ? 'Storno · Vorgang S-' : 'Storno Nr. ' }}{{ pendingRefundSale.reversal.saleId }} zu {{ saleLabel(pendingRefundSale) }}.
          Prüfen Sie zuerst am Kartenterminal, dass die Erstattung erfolgreich durchgeführt wurde.
        </p>
        <p class="refund-amount">
          Erstatteter Kartenbetrag: <strong>{{ formatEuro(pendingRefundSale.reversal.cardRefundCents) }}</strong>
        </p>
        <label class="refund-check">
          <input v-model="refundChecked" type="checkbox" :disabled="locked">
          Ich habe am Terminal geprüft: {{ formatEuro(pendingRefundSale.reversal.cardRefundCents) }}
          wurden erfolgreich auf die Karte erstattet.
        </label>
        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>
        <div class="storno-actions">
          <button
            type="button"
            class="secondary-button cancel-refund"
            :disabled="busy"
            @click="cancelRefund"
          >
            Abbrechen
          </button>
          <button
            type="button"
            class="primary-button confirm-refund"
            :disabled="locked || !refundChecked"
            @click="confirmRefund"
          >
            {{ busy ? 'Wird gespeichert …' : 'Erstattung bestätigen' }}
          </button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.dialog-backdrop {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: grid;
  place-items: center;
  padding: 12px;
  background: rgb(18 40 64 / .48);
}
.dialog-card {
  width: min(820px, 100%);
  max-height: calc(100dvh - 24px);
  overflow: hidden;
  display: flex;
  flex-direction: column;
  border-radius: 18px;
  background: white;
  color: var(--ink, #122840);
  box-shadow: 0 20px 60px rgb(18 40 64 / .28);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
  outline: none;
}
.dialog-card *,
.storno-card * { box-sizing: border-box; }
.dialog-card :is(h2, h3, h4, p, ul, dl) { margin: 0; }
.dialog-head {
  flex: 0 0 auto;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 16px 22px 12px;
  border-bottom: 1px solid var(--line, #dde4ed);
}
.head-title { display: flex; align-items: center; gap: 10px; }
.head-title svg { color: #175cd3; }
.eyebrow {
  margin-bottom: 2px !important;
  color: var(--muted, #53687f);
  font-size: .8rem;
  font-weight: 750;
  letter-spacing: .04em;
  text-transform: uppercase;
}
h2 { font-size: 1.3rem; letter-spacing: -.03em; }
.dialog-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 16px 22px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}
button,
textarea {
  font: inherit;
  color: inherit;
}
button {
  cursor: pointer;
  touch-action: manipulation;
}
button:disabled { cursor: default; opacity: .55; }
button:focus-visible,
textarea:focus-visible {
  outline: 3px solid var(--primary, #175cd3);
  outline-offset: 2px;
}
button.icon-button {
  display: grid;
  place-items: center;
  min-width: 46px;
  min-height: 46px;
  border: 1px solid #d5e0ed;
  border-radius: 12px;
  background: #f5f8fc;
}
.empty-list {
  padding: 22px;
  border-radius: 13px;
  background: #f3f7fc;
  color: var(--muted, #53687f);
  text-align: center;
}
.sales-list { display: flex; flex-direction: column; gap: 12px; }
.sale-card {
  display: flex;
  flex-direction: column;
  gap: 9px;
  padding: 14px;
  border: 1px solid var(--line, #dde4ed);
  border-radius: 14px;
  background: #fbfcfe;
}
.sale-card--reversed { background: #f6f7f9; opacity: .86; }
.sale-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}
.sale-head h3 { font-size: 1.08rem; }
.sale-time {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  margin-top: 2px !important;
  color: var(--muted, #53687f);
  font-size: .82rem;
}
.sale-head-right {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
  justify-content: flex-end;
}
.sale-total { font-size: 1.18rem; font-weight: 800; white-space: nowrap; }
.badge-reversed {
  padding: 3px 9px;
  border-radius: 999px;
  background: #fde8e7;
  color: #9c1c14;
  font-size: .78rem;
  font-weight: 750;
}
.sale-lines {
  list-style: none;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.sale-lines li {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding-top: 5px;
  border-top: 1px dashed #dde4ed;
}
.sale-line-row {
  display: flex;
  justify-content: space-between;
  gap: 10px;
  font-size: .93rem;
}
.sale-line-row strong { white-space: nowrap; }
.sale-line-detail { color: var(--muted, #53687f); font-size: .82rem; overflow-wrap: anywhere; }
.sale-extra {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  padding: 5px 8px;
  border-radius: 8px;
  background: #fff7e3;
  color: #6b4700;
  font-size: .84rem;
  font-weight: 600;
  overflow-wrap: anywhere;
}
.sale-extra svg { flex: none; margin-top: 1px; }
.payment-details {
  padding: 9px 10px;
  border-radius: 10px;
  background: #f0f5fb;
}
.payment-details h4 { font-size: .82rem; color: var(--muted, #53687f); margin-bottom: 4px; }
.payment-details ul {
  list-style: none;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.payment-details li {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  font-size: .86rem;
  font-weight: 600;
  line-height: 1.35;
}
.payment-details li svg { flex: none; margin-top: 1px; color: #175cd3; }
.muted { color: var(--muted, #53687f); font-size: .86rem; }
.reversal-info {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 10px;
  border-radius: 9px;
  background: #fde8e7;
  color: #7f1d1d;
  font-size: .86rem;
  font-weight: 650;
  overflow-wrap: anywhere;
}
.refund-state {
  display: flex;
  align-items: flex-start;
  gap: 5px;
  padding: 5px 8px;
  border-radius: 7px;
}
.refund-state svg { flex: none; margin-top: 2px; }
.refund-state--open { background: #fff1d6; color: #7a4100; }
.refund-state--done { background: #e3f6ea; color: #17603a; }
.sale-actions { display: flex; justify-content: flex-end; }
.receipt-actions { display: flex; flex-wrap: wrap; gap: 8px; }
.receipt-button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 44px;
  padding: 0 13px;
  border: 1px solid #cfdbea;
  border-radius: 10px;
  background: white;
  color: var(--ink, #122840);
  font-weight: 700;
}
.receipt-button svg { color: #175cd3; }
.receipt-reversal-button { border-color: #f0b8b4; }
.receipt-reversal-button svg { color: #a1251d; }
.history-search {
  flex: 0 0 auto;
  display: flex;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 8px;
  padding: 12px 22px;
  border-bottom: 1px solid var(--line, #dde4ed);
  background: #f7f9fc;
}
.search-field { display: flex; flex-direction: column; gap: 3px; font-size: .8rem; font-weight: 700; color: var(--muted, #53687f); }
.search-amount { width: 110px; }
.search-field input {
  min-height: 52px;
  padding: 0 12px;
  border: 1px solid #cfdbea;
  border-radius: 12px;
  background: white;
  color: var(--ink, #122840);
  font: inherit;
  font-size: 1rem;
  font-weight: 600;
  user-select: text;
  -webkit-user-select: text;
}
.search-number { width: 170px; }
.search-date { width: 180px; }
.search-field input:focus-visible { outline: 3px solid var(--primary, #175cd3); outline-offset: 2px; }
.search-submit,
.search-reset { display: inline-flex; align-items: center; gap: 6px; }
.search-error,
.search-active { flex: 1 1 100%; margin: 0; }
.search-active { color: #164eb2; font-size: .86rem; font-weight: 700; }
.refund-button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 44px;
  padding: 0 13px;
  border: 1px solid #b9d5fa;
  border-radius: 10px;
  background: #edf4ff;
  color: #164eb2;
  font-weight: 700;
}
.storno-button {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  min-height: 44px;
  padding: 0 13px;
  border: 1px solid #f0b8b4;
  border-radius: 10px;
  background: white;
  color: #a1251d;
  font-weight: 700;
}
.notice { padding: 9px 11px; border-radius: 10px; font-size: .9rem; font-weight: 600; }
.notice--error { background: #ffebeb; color: #942627; }
.notice--warning { background: #fff1d6; color: #7a4100; line-height: 1.4; }
.hint { color: var(--muted, #53687f); font-size: .84rem; }
.dialog-actions {
  flex: 0 0 auto;
  display: flex;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: 8px;
  padding: 12px 22px 18px;
  border-top: 1px solid var(--line, #dde4ed);
  background: white;
}
.dialog-actions > .secondary-button:last-child { margin-left: auto; }
.pager { display: flex; gap: 8px; }
.pager .secondary-button { display: inline-flex; align-items: center; gap: 4px; }
.secondary-button,
.search-reset,
.danger-button,
.primary-button {
  min-height: 50px;
  padding: 0 17px;
  border-radius: 12px;
  font-weight: 750;
  font-size: .98rem;
}
.secondary-button,
.search-reset { border: 1px solid #cfdbea; background: white; }
.danger-button { border: none; background: #b42318; color: white; }
.primary-button { border: none; background: var(--primary, #175cd3); color: white; }
.storno-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: grid;
  place-items: center;
  padding: 16px;
  background: rgb(18 40 64 / .55);
}
.storno-card {
  width: min(520px, 100%);
  max-height: calc(100dvh - 32px);
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 20px;
  border-radius: 18px;
  background: white;
  color: var(--ink, #122840);
  box-shadow: 0 20px 60px rgb(18 40 64 / .32);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
}
.storno-head { display: flex; align-items: center; gap: 8px; color: #9c1c14; }
.storno-head h3 { font-size: 1.15rem; color: var(--ink, #122840); }
.storno-hint { color: var(--muted, #53687f); font-size: .9rem; line-height: 1.45; }
.storno-card :is(h3, p, dl, dd) { margin: 0; }
.storno-shares {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 12px;
  border-radius: 11px;
  background: #f3f7fc;
}
.storno-share { display: flex; justify-content: space-between; gap: 12px; font-size: .93rem; }
.storno-share dt { display: inline-flex; align-items: center; gap: 6px; color: var(--muted, #53687f); }
.storno-share dd { font-weight: 750; white-space: nowrap; }
.storno-share--total { padding-top: 5px; border-top: 1px solid #dde4ed; font-size: 1rem; }
.storno-share--total dt { color: var(--ink, #122840); font-weight: 750; }
.refund-head { color: #175cd3; }
.refund-amount { font-size: .98rem; }
.refund-check {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 10px 12px;
  border: 1px solid #cfdbea;
  border-radius: 12px;
  font-size: .92rem;
  font-weight: 650;
  line-height: 1.4;
}
.refund-check input { flex: none; width: 24px; height: 24px; margin: 0; }
.storno-card label { font-size: .92rem; font-weight: 700; margin-top: 2px; }
.storno-card textarea {
  width: 100%;
  min-height: 84px;
  padding: 10px 12px;
  border: 1px solid #cfdbea;
  border-radius: 12px;
  background: #fbfcfe;
  resize: vertical;
  user-select: text;
  -webkit-user-select: text;
}
.storno-actions {
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 4px;
}
@media (max-width: 600px) {
  .dialog-head, .dialog-body, .dialog-actions, .history-search { padding-inline: 16px; }
  .storno-actions { flex-direction: column-reverse; }
}
</style>
