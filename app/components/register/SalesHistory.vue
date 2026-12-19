<script setup lang="ts">
import {
  AlertTriangle,
  Banknote,
  Clock3,
  CreditCard,
  History,
  StickyNote,
  Undo2,
  X,
} from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  calculateLineTotalCents,
  formatEuro,
  MAX_NOTE_LENGTH,
} from '../../domain/register'
import type { SaleHistoryEntry, StornoPayload } from './types'

const props = defineProps<{
  sales: readonly SaleHistoryEntry[]
  busy?: boolean
  error?: string
}>()

const emit = defineEmits<{
  reverse: [payload: StornoPayload]
  close: []
}>()

const dialog = ref<HTMLElement>()
const reasonInput = ref<HTMLTextAreaElement>()
const pendingSaleId = ref<number | null>(null)
const reason = ref('')
const submitted = ref(false)
const localError = ref('')

const locked = computed(() => props.busy === true || submitted.value)
const pendingSale = computed(() =>
  pendingSaleId.value === null
    ? undefined
    : props.sales.find(sale => sale.saleId === pendingSaleId.value),
)
const reasonValid = computed(() => reason.value.trim() !== '')

function openStorno(sale: SaleHistoryEntry): void {
  if (locked.value || sale.reversed) return
  pendingSaleId.value = sale.saleId
  reason.value = ''
  submitted.value = false
  localError.value = ''
  nextTick(() => reasonInput.value?.focus())
}

function cancelStorno(): void {
  if (props.busy) return
  pendingSaleId.value = null
  reason.value = ''
  submitted.value = false
  localError.value = ''
}

function confirmStorno(): void {
  if (locked.value || pendingSaleId.value === null) return
  const trimmed = reason.value.trim()
  if (trimmed === '') {
    localError.value = 'Bitte geben Sie einen Stornogrund an.'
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

function close(): void {
  if (locked.value) return
  emit('close')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.stopPropagation()
  if (pendingSaleId.value !== null) {
    cancelStorno()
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
    if (!sale || sale.reversed) {
      pendingSaleId.value = null
      reason.value = ''
      submitted.value = false
      localError.value = ''
    }
  }
})

watch(() => props.busy, (busy, wasBusy) => {
  if (busy) {
    submitted.value = true
  } else if (wasBusy) {
    submitted.value = false
  }
})

watch(() => props.error, (error) => {
  if (error) {
    submitted.value = false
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
      :inert="!!pendingSale"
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

      <div class="dialog-body">
        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>
        <p v-if="sales.length === 0" class="empty-list">
          Noch keine abgeschlossenen Verkäufe vorhanden.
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
                <h3>Verkauf Nr. {{ sale.saleId }}</h3>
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
                  <span>{{ line.quantity }}× {{ line.name }}</span>
                  <strong>{{ formatEuro(calculateLineTotalCents(line)) }}</strong>
                </div>
                <span v-if="line.extras.length > 0" class="sale-line-detail">
                  Extras:
                  {{ line.extras.map(extra =>
                    `${extra.name} (${extra.priceCents === 0 ? 'kostenlos' : formatEuro(extra.priceCents)})`
                  ).join(', ') }}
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
                    <template v-if="payment.tenderedCents > payment.amountCents">
                      · Rückgeld {{ formatEuro(payment.tenderedCents - payment.amountCents) }}
                    </template>
                  </span>
                  <span v-else>
                    Karte: {{ formatEuro(payment.amountCents) }} ·
                    {{ payment.confirmed ? 'am Terminal bestätigt' : 'nicht bestätigt' }}
                  </span>
                </li>
              </ul>
            </section>

            <p v-for="group in sale.vatBreakdown" :key="group.vatRate" class="sale-extra">
              {{ group.vatRate }} % USt · {{ formatEuro(group.vatCents) }} in {{ formatEuro(group.grossCents) }} brutto
            </p>
            <p v-if="sale.reversed" class="reversal-info" role="note">
              <span v-if="sale.reversal">
                Storno Nr. {{ sale.reversal.saleId }} · {{ sale.reversal.timestamp }} · {{ formatEuro(sale.reversal.totalCents) }}<br>
              </span>
              {{ sale.reversalReason ? `Grund: ${sale.reversalReason}` : 'Kein Grund gespeichert.' }}
            </p>

            <footer v-if="!sale.reversed" class="sale-actions">
              <button
                type="button"
                class="storno-button"
                :disabled="locked"
                :aria-label="`Verkauf Nr. ${sale.saleId} stornieren`"
                @click="openStorno(sale)"
              >
                <Undo2 :size="17" aria-hidden="true" /> Stornieren
              </button>
            </footer>
          </article>
        </div>
      </div>

      <footer class="dialog-actions">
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
          <h3 id="storno-title">Verkauf Nr. {{ pendingSale.saleId }} stornieren?</h3>
        </div>
        <p id="storno-hint" class="storno-hint">
          Die Stornierung wird als verknüpfte Gegenbuchung gespeichert. Der ursprüngliche
          Verkauf und seine Zahlungshistorie bleiben erhalten.
          <strong v-if="pendingSale.payments.some(p => p.method === 'card')">
            Bitte erstatten Sie den Kartenanteil separat am Terminal.
          </strong>
        </p>
        <p class="storno-total">
          Betrag: <strong>{{ formatEuro(pendingSale.totalCents) }}</strong>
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
        <p v-if="!reasonValid" class="hint">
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
  overflow-y: auto;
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
  padding: 8px 10px;
  border-radius: 9px;
  background: #fde8e7;
  color: #7f1d1d;
  font-size: .86rem;
  font-weight: 650;
  overflow-wrap: anywhere;
}
.sale-actions { display: flex; justify-content: flex-end; }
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
.hint { color: var(--muted, #53687f); font-size: .84rem; }
.dialog-actions {
  display: flex;
  justify-content: flex-end;
  padding: 12px 22px 18px;
  border-top: 1px solid var(--line, #dde4ed);
}
.secondary-button,
.danger-button {
  min-height: 50px;
  padding: 0 17px;
  border-radius: 12px;
  font-weight: 750;
  font-size: .98rem;
}
.secondary-button { border: 1px solid #cfdbea; background: white; }
.danger-button { border: none; background: #b42318; color: white; }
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
.storno-total { font-size: .95rem; }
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
  .dialog-head, .dialog-body, .dialog-actions { padding-inline: 16px; }
  .storno-actions { flex-direction: column-reverse; }
}
</style>
