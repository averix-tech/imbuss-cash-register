<script setup lang="ts">
import { convertedCents, rateText, type Currency } from '../../domain/currency'
import type { CardMode } from './types'
import NumPad from '../touch/NumPad.vue'
import { writeKey } from '../touch/input'
import { Banknote, CreditCard, Split, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  formatEuro,
  validatePayments,
  type Payment,
  type VatBreakdown,
} from '../../domain/register'
import type { TerminalApi } from '../payments/desktop'
import { providerLabels, type Provider } from '../payments/types'
import { centsToEuroInput, parseEuroToCents } from './euro'

type PaymentMode = 'cash' | 'card' | 'split'

const props = defineProps<{
  currencies?: Currency[]
  api?: TerminalApi
  totalCents: number
  vatGroups: readonly VatBreakdown[]
  busy?: boolean
  error?: string
}>()

const emit = defineEmits<{
  reserve: [payments: Payment[], cardMode?: CardMode]
  cancel: []
}>()

const dialog = ref<HTMLElement>()
const mode = ref<PaymentMode>('cash')
const provider = ref<Provider>()
const configError = ref(false)
const cardMode = ref<CardMode>('terminal')
const selectable = computed(() => mode.value !== 'cash' && provider.value && provider.value !== 'manual')
const integrated = computed(() => selectable.value && cardMode.value === 'terminal')
const cashField = ref<HTMLInputElement>()
const cardField = ref<HTMLInputElement>()
const padTarget = ref<'cash' | 'card'>('cash')
function press(key: string) {
  const field = mode.value === 'split' && padTarget.value === 'card' ? cardField.value : cashField.value
  if (!field || locked.value) return
  field.focus()
  writeKey(field, key)
}
const cashGivenInput = ref('')
const cardAmountInput = ref('')
const submitted = ref(false)
const localError = ref('')

const locked = computed(() => props.busy === true || submitted.value)
const validTotal = computed(() => Number.isSafeInteger(props.totalCents) && props.totalCents > 0)

const splitError = computed(() => {
  if (mode.value !== 'split') return ''
  if (!validTotal.value) return 'Gesamtbetrag ist ungültig.'
  const raw = cardAmountInput.value.trim()
  if (raw === '') return 'Bitte geben Sie den Kartenanteil ein.'
  const cents = parseEuroToCents(raw)
  if (cents === null) {
    return 'Bitte geben Sie einen gültigen Eurobetrag mit höchstens zwei Nachkommastellen ein.'
  }
  if (cents <= 0) return 'Der Kartenanteil muss größer als 0 sein.'
  if (cents >= props.totalCents) return 'Der Kartenanteil muss kleiner als der Gesamtbetrag sein.'
  return ''
})

const splitCardCents = computed<number | null>(() => {
  if (mode.value !== 'split' || splitError.value !== '') return null
  return parseEuroToCents(cardAmountInput.value)
})

const code = ref('')
const currencies = computed(() => props.currencies?.filter(c => c.active) ?? [])
const currency = computed(() => currencies.value.find(c => c.code === code.value))
watch(code, () => { cashGivenInput.value = ''; padTarget.value = 'cash' })
const foreign = computed(() => currency.value ? { foreign: {
  currency: currency.value.code, rate: currency.value.rate, units: parseEuroToCents(cashGivenInput.value) ?? 0,
} } : {})

const cashInputError = computed(() => {
  if (mode.value === 'card') return ''
  const raw = cashGivenInput.value.trim()
  if (raw === '') return ''
  return parseEuroToCents(raw) === null
    ? 'Bitte geben Sie einen gültigen Bargeldbetrag mit höchstens zwei Nachkommastellen ein.'
    : ''
})

const shownInputError = computed(() => splitError.value || cashInputError.value)

const cashDueCents = computed<number | null>(() => {
  if (!validTotal.value || mode.value === 'card') return null
  if (mode.value === 'cash') return props.totalCents
  if (splitCardCents.value === null) return null
  return props.totalCents - splitCardCents.value
})

const cashGivenCents = computed<number | null>(() => {
  if (mode.value === 'card' || cashGivenInput.value.trim() === '') return null
  const units = parseEuroToCents(cashGivenInput.value)
  return units !== null && currency.value ? convertedCents(units, currency.value.rate) : units
})

const previewOpenCents = computed<number | null>(() => {
  if (mode.value === 'card') {
    if (!validTotal.value) return null
    return props.totalCents
  }
  if (cashDueCents.value === null) return null
  if (cashGivenCents.value === null) return cashDueCents.value
  return Math.max(cashDueCents.value - cashGivenCents.value, 0)
})

const previewChangeCents = computed<number | null>(() => {
  if (mode.value === 'card') return null
  if (cashDueCents.value === null || cashGivenCents.value === null) return null
  if (cashGivenCents.value < cashDueCents.value) return null
  return cashGivenCents.value - cashDueCents.value
})

const roundUp = ref(false)
const tipCents = computed(() => roundUp.value ? previewChangeCents.value ?? 0 : 0)
watch([mode, cashGivenInput, cardAmountInput, () => props.totalCents], () => { roundUp.value = false })

const canConfirm = computed(() => {
  if (props.api && mode.value !== 'cash' && !provider.value) return false
  if (locked.value || !validTotal.value || shownInputError.value !== '') return false
  if (mode.value === 'cash') {
    return cashGivenCents.value !== null
      && cashDueCents.value !== null
      && cashGivenCents.value >= cashDueCents.value
  }
  if (mode.value === 'card') return true
  return splitCardCents.value !== null
    && cashGivenCents.value !== null
    && cashDueCents.value !== null
    && cashGivenCents.value >= cashDueCents.value
})

function selectMode(nextMode: PaymentMode): void {
  if (locked.value) return
  padTarget.value = 'cash'
  mode.value = nextMode
}

function setCashGiven(cents: number): void {
  if (locked.value) return
  padTarget.value = 'cash'
  cashGivenInput.value = centsToEuroInput(cents)
}

function setPassend(): void {
  if (cashDueCents.value !== null) setCashGiven(cashDueCents.value)
}

function buildPayments(): Payment[] | null {
  if (!validTotal.value) return null
  if (mode.value === 'cash') {
    if (cashGivenCents.value === null) return null
    return [{
      method: 'cash',
      amountCents: props.totalCents,
      tenderedCents: cashGivenCents.value,
      ...foreign.value,
      ...(tipCents.value ? { tipCents: tipCents.value } : {}),
      confirmed: true,
    }]
  }
  if (mode.value === 'card') {
    return [{
      method: 'card',
      amountCents: props.totalCents,
      tenderedCents: props.totalCents,
      confirmed: true,
    }]
  }
  if (splitCardCents.value === null || cashDueCents.value === null || cashGivenCents.value === null) {
    return null
  }
  return [
    {
      method: 'cash',
      amountCents: cashDueCents.value,
      tenderedCents: cashGivenCents.value,
      ...foreign.value,
      ...(tipCents.value ? { tipCents: tipCents.value } : {}),
      confirmed: true,
    },
    {
      method: 'card',
      amountCents: splitCardCents.value,
      tenderedCents: splitCardCents.value,
      confirmed: true,
    },
  ]
}

function confirm(): void {
  if (!canConfirm.value) return
  const payments = buildPayments()
  if (!payments) return
  try {
    validatePayments(payments, props.totalCents)
  } catch (error) {
    localError.value = error instanceof Error ? error.message : 'Zahlung ist ungültig.'
    return
  }
  localError.value = ''
  submitted.value = true
  const pending = payments.map(p => ({ ...p, confirmed: false }))
  if (selectable.value) emit('reserve', pending, cardMode.value)
  else emit('reserve', pending)
}

function cancel(): void {
  if (locked.value) return
  emit('cancel')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.stopPropagation()
    cancel()
  }
}

watch(mode, () => {
  submitted.value = false
  localError.value = ''
})

watch(cardAmountInput, () => {
  submitted.value = false
  localError.value = ''
})

watch(() => props.totalCents, () => {
  submitted.value = false
  localError.value = ''
})

watch(cashGivenInput, () => {
  submitted.value = false
  localError.value = ''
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
  if (props.api) {
    props.api.config().then(config => { provider.value = config.provider })
      .catch(() => { configError.value = true })
  }
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
})
</script>

<template>
  <div class="dialog-backdrop">
    <section
      ref="dialog"
      class="dialog-card"
      :class="{ split: mode === 'split' }"
      role="dialog"
      aria-modal="true"
      aria-labelledby="payment-dialog-title"
      :aria-busy="busy === true"
      tabindex="-1"
    >
      <header class="dialog-head">
        <div>
          <p class="eyebrow">Kassieren</p>
          <h2 id="payment-dialog-title">Zahlung</h2>
        </div>
        <button
          type="button"
          class="icon-button"
          :disabled="locked"
          aria-label="Dialog schließen"
          @click="cancel"
        >
          <X :size="22" />
        </button>
      </header>

      <div class="dialog-body">
        <div class="payment-column">
          <div class="mode-switch" role="group" aria-label="Zahlungsart">
            <button
              type="button"
              data-mode="cash"
              class="mode-button"
              :class="{ active: mode === 'cash' }"
              :aria-pressed="mode === 'cash'"
              :disabled="locked"
              @click="selectMode('cash')"
            >
              <Banknote :size="22" aria-hidden="true" /> Bar
            </button>
            <button
              type="button"
              data-mode="card"
              class="mode-button"
              :class="{ active: mode === 'card' }"
              :aria-pressed="mode === 'card'"
              :disabled="locked"
              @click="selectMode('card')"
            >
              <CreditCard :size="22" aria-hidden="true" /> Karte
            </button>
            <button
              type="button"
              data-mode="split"
              class="mode-button"
              :class="{ active: mode === 'split' }"
              :aria-pressed="mode === 'split'"
              :disabled="locked"
              @click="selectMode('split')"
            >
              <Split :size="22" aria-hidden="true" /> Bar + Karte
            </button>
          </div>

          <section v-if="mode !== 'cash'" class="payment-section" aria-labelledby="payment-card-heading">
            <div v-if="selectable && provider" class="card-modes" role="group" aria-labelledby="payment-card-heading">
              <span id="payment-card-heading" hidden>Kartenzahlung</span>
              <button type="button" :disabled="locked" :aria-pressed="cardMode === 'terminal'" @click="cardMode = 'terminal'">{{ providerLabels[provider] }}</button>
              <button type="button" :disabled="locked" :aria-pressed="cardMode === 'manual'" @click="cardMode = 'manual'">Karte manuell</button>
            </div>
            <h3 v-else id="payment-card-heading">
              <CreditCard :size="18" aria-hidden="true" /> Kartenzahlung
            </h3>
            <div v-if="mode === 'split'" class="field">
              <label for="payment-card-amount">Kartenanteil in Euro</label>
              <div class="input-row">
                <input
                  id="payment-card-amount" ref="cardField" data-inline-pad @focus="padTarget = 'card'"
                  v-model="cardAmountInput"
                  type="text"
                  inputmode="decimal"
                  placeholder="z. B. 10,00"
                  :disabled="locked"
                >
                <span class="suffix">€</span>
              </div>
            </div>
          </section>

          <section v-if="mode !== 'card'" class="payment-section" aria-labelledby="payment-cash-heading">
            <h3 id="payment-cash-heading">
              <Banknote :size="18" aria-hidden="true" /> Barzahlung
            </h3>
            <p v-if="mode === 'split'" class="due-line">
              Bar zu zahlen:
              <strong>{{ cashDueCents === null ? '—' : formatEuro(cashDueCents) }}</strong>
            </p>
            <div class="field">
              <select v-if="currencies.length" v-model="code" aria-label="Währung" :disabled="locked">
                <option value="">EUR · Euro</option>
                <option v-for="c in currencies" :key="c.code" :value="c.code">{{ c.code }} · {{ c.name }}</option>
              </select>
              <label for="payment-cash-given">Vorgesehenes Bargeld in {{ currency?.code ?? 'Euro' }}</label>
              <div class="input-row">
                <input
                  id="payment-cash-given" ref="cashField" data-inline-pad @focus="padTarget = 'cash'"
                  v-model="cashGivenInput"
                  type="text"
                  inputmode="decimal"
                  placeholder="z. B. 20,00"
                  :disabled="locked"
                >
                <span class="suffix">{{ currency?.code ?? '€' }}</span>
              </div>
            </div>
            <p v-if="currency">Kurs {{ rateText(currency.rate) }} · {{ cashGivenCents === null ? '–' : formatEuro(cashGivenCents) }} · Rückgeld in EUR</p>
            <div v-else class="quick-row" role="group" aria-label="Bargeld-Voreinstellungen">
              <button
                type="button"
                class="quick-button"
                :disabled="locked || cashDueCents === null"
                @click="setPassend"
              >
                Passend
              </button>
              <button
                v-for="amount in [1000, 2000, 5000, 10000, 20000]"
                :key="amount"
                type="button"
                class="quick-button"
                :disabled="locked"
                :aria-label="`${amount / 100} Euro gegeben`"
                @click="setCashGiven(amount)"
              >
                {{ amount / 100 }} €
              </button>
            </div>
          </section>

          <p v-if="shownInputError" class="notice notice--error" role="alert">
            {{ shownInputError }}
          </p>
          <p v-if="localError" class="notice notice--error" role="alert">{{ localError }}</p>
          <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>
        </div>

        <div v-if="mode !== 'card'" class="cash-pad">
          <span>{{ padTarget === 'card' ? 'Kartenanteil' : 'Bargeld' }}</span>
          <NumPad :disabled="locked" @press="press" />
        </div>
        <aside class="summary-column" aria-label="Zahlungsübersicht">
          <div class="total-panel">
            <span>Zu zahlen</span>
            <strong class="total-value">{{ formatEuro(totalCents) }}</strong>
          </div>

          <dl class="payment-preview" aria-live="polite">
            <template v-if="mode === 'card'">
              <div class="open-row">
                <dt>Noch offen</dt>
                <dd class="open-amount">{{ formatEuro(totalCents) }}</dd>
              </div>
            </template>
            <template v-else>
              <div v-if="mode === 'split' && splitCardCents !== null" class="split-row">
                <dt>Kartenanteil</dt>
                <dd>{{ formatEuro(splitCardCents) }}</dd>
              </div>
              <div v-if="previewOpenCents !== null && previewOpenCents > 0" class="open-row">
                <dt>{{ mode === 'split' ? 'Bar noch offen' : 'Noch offen' }}</dt>
                <dd class="open-amount">{{ formatEuro(previewOpenCents) }}</dd>
              </div>
              <div v-else-if="previewChangeCents !== null" class="change-row">
                <dt>
                  <button v-if="previewChangeCents" class="tip-button" type="button" :disabled="locked"
                    :aria-pressed="roundUp" @click="roundUp = !roundUp">
                    {{ roundUp ? '✓ Trinkgeld' : 'Stimmt so' }} · {{ formatEuro(previewChangeCents) }}
                  </button>
                  <span v-else>Rückgeld</span>
                </dt>
                <dd class="change-amount"><small v-if="previewChangeCents">Rückgeld </small>{{ formatEuro(previewChangeCents - tipCents) }}</dd>
              </div>
              <div v-if="mode === 'split'" class="card-status-row">
                <dt>Karte</dt>
                <dd>noch offen</dd>
              </div>
            </template>
          </dl>

          <section class="vat-section" aria-labelledby="payment-vat-title">
            <h3 id="payment-vat-title">Umsatzsteuer (enthalten)</h3>
            <table v-if="vatGroups.length > 0" class="vat-table">
              <thead>
                <tr>
                  <th scope="col">Satz</th>
                  <th scope="col">Brutto</th>
                  <th scope="col">Netto</th>
                  <th scope="col">USt</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="group in vatGroups" :key="group.vatRate">
                  <th scope="row">{{ group.vatRate.toLocaleString('de-AT') }} %</th>
                  <td>{{ formatEuro(group.grossCents) }}</td>
                  <td>{{ formatEuro(group.netCents) }}</td>
                  <td>{{ formatEuro(group.vatCents) }}</td>
                </tr>
              </tbody>
            </table>
            <p v-else class="hint">Keine Umsatzsteuerangaben verfügbar.</p>
          </section>
          <p class="terminal-info">
            <template v-if="mode === 'cash'">Erst nach dem Speichern Geld annehmen.</template>
            <template v-else-if="configError">Terminalstatus unklar. Unter „Schicht“ die Einstellungen prüfen.</template>
            <template v-else-if="api && !provider">Terminal wird geprüft …</template>
            <template v-else-if="integrated && provider">{{ providerLabels[provider] }} startet nach dem Speichern automatisch.</template>
            <template v-else>Erst nach dem Speichern am externen Terminal kassieren.</template>
            <span v-if="mode !== 'cash'"> Die Kasse erfasst keine Kartendaten.</span>
          </p>
        </aside>
      </div>

      <footer class="dialog-actions">
        <button
          type="button"
          class="secondary-button cancel-button"
          :disabled="locked"
          @click="cancel"
        >
          Abbrechen
        </button>
        <button
          type="button"
          class="primary-button confirm-button"
          :disabled="!canConfirm"
          @click="confirm"
        >
          {{ busy ? 'Wird gespeichert …' : integrated ? 'Terminal starten' : 'Zahlung vorbereiten' }}
        </button>
      </footer>
    </section>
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
  width: min(1060px, 100%);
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
.dialog-card * { box-sizing: border-box; }
.dialog-card :is(h2, h3, p, dl, dd) { margin: 0; }
.dialog-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 16px 22px 12px;
  border-bottom: 1px solid var(--line, #dde4ed);
}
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
  display: grid;
  grid-template-columns: minmax(0, 1.15fr) minmax(270px, .85fr);
  gap: 20px;
  align-items: start;
}
.dialog-body:has(.cash-pad) {
  grid-template-columns: minmax(0, 1fr) minmax(223px, .68fr) minmax(265px, .8fr);
  gap: 14px;
  padding-inline: 16px;
}
.cash-pad { display: grid; align-self: center; gap: 10px; font-weight: 700; }
@media (max-width: 1030px) {
  .mode-button { padding-inline: 4px; font-size: .9rem; }
  .mode-button svg { display: none; }
}
.payment-column,
.summary-column {
  display: flex;
  flex-direction: column;
  gap: 14px;
  min-width: 0;
}
button,
input {
  font: inherit;
  color: inherit;
}
button {
  cursor: pointer;
  touch-action: manipulation;
}
button:disabled { cursor: default; opacity: .55; }
button:focus-visible,
input:focus-visible {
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
.card-modes { display: flex; gap: 6px; }
.card-modes button { flex: 1; min-height: 52px; border: 1px solid #cfdbea; border-radius: 10px; background: white; font-weight: 700; }
.card-modes [aria-pressed=true] { color: white; background: #175cd3; }
.mode-switch {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
  padding: 4px;
  border-radius: 13px;
  background: #edf3fa;
}
.mode-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 52px;
  padding: 0 8px;
  border: none;
  border-radius: 10px;
  background: transparent;
  font-weight: 750;
  font-size: .96rem;
}
.mode-button.active {
  background: white;
  color: #164eb2;
  box-shadow: 0 1px 5px #1a345424;
}
.payment-section {
  display: flex;
  flex-direction: column;
  gap: 9px;
  padding: 12px;
  border: 1px solid var(--line, #dde4ed);
  border-radius: 14px;
  background: #fbfcfe;
}
.payment-section h3 {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: .98rem;
}
.field { display: flex; flex-direction: column; gap: 5px; }
.field label { font-size: .88rem; font-weight: 700; color: var(--muted, #53687f); }
.input-row { display: flex; align-items: center; gap: 8px; }
.input-row input {
  flex: 1;
  min-width: 0;
  min-height: 48px;
  padding: 9px 11px;
  border: 1px solid #cfdbea;
  border-radius: 11px;
  background: white;
  font-size: 1.15rem;
  font-weight: 700;
  user-select: text;
  -webkit-user-select: text;
}
.suffix { font-size: 1.1rem; font-weight: 750; color: var(--muted, #53687f); }
.terminal-info {
  padding: 9px 10px;
  border-radius: 10px;
  background: #eef5ff;
  color: #27496f;
  font-size: .86rem;
  line-height: 1.4;
}
.due-line { font-size: .92rem; color: var(--muted, #53687f); }
.due-line strong { color: var(--ink, #122840); font-size: 1rem; }
select { min-height: 52px; font: inherit; border-radius: 9px; border: 1px solid #cfdbea; }
.quick-row { display: flex; flex-wrap: wrap; gap: 6px; }
.quick-button {
  min-height: 52px;
  flex: 1 0 auto;
  padding: 0 13px;
  border: 1px solid #cfdbea;
  border-radius: 10px;
  background: white;
  font-weight: 700;
  font-size: .92rem;
}
.notice { padding: 9px 11px; border-radius: 10px; font-size: .9rem; font-weight: 600; }
.notice--error { background: #ffebeb; color: #942627; }
.total-panel {
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding: 12px 14px;
  border-radius: 14px;
  background: #122840;
  color: white;
}
.total-panel span { color: #c6d5e6; font-size: .86rem; font-weight: 650; }
.total-value { font-size: clamp(1.9rem, 3vw, 2.45rem); line-height: 1.1; letter-spacing: -.04em; font-weight: 800; }
.payment-preview {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 11px 13px;
  border-radius: 13px;
  background: #f3f7fc;
}
.payment-preview > div {
  display: flex;
  justify-content: space-between;
  align-items: baseline;
  gap: 10px;
}
.payment-preview dt { color: var(--muted, #53687f); font-size: .88rem; font-weight: 650; }
.payment-preview dd { font-weight: 800; text-align: right; }
.open-row .open-amount { color: #9a3412; font-size: 1.12rem; }
.payment-preview > .change-row { align-items: center; flex-wrap: wrap; }
.tip-button { min-height: 44px; padding: 6px 9px; border: 1px solid #aac6ef; border-radius: 9px; background: white; }
.tip-button[aria-pressed="true"] { color: white; background: #146645; border-color: #146645; }
.change-amount small { font-size: .82rem; font-weight: 600; }
.change-row .change-amount { color: #0b6b47; font-size: 1.18rem; }
.card-status-row dd { font-size: .88rem; }
.vat-section { display: flex; flex-direction: column; gap: 6px; }
.vat-section h3 { font-size: .95rem; }
.vat-table {
  width: 100%;
  border-collapse: collapse;
  font-size: .82rem;
}
.vat-table th,
.vat-table td {
  padding: 5px 4px;
  text-align: right;
  border-bottom: 1px solid var(--line, #dde4ed);
  white-space: nowrap;
}
.vat-table th:first-child { text-align: left; }
.vat-table thead th {
  color: var(--muted, #53687f);
  font-size: .75rem;
  font-weight: 700;
}
.vat-table tbody th { font-weight: 750; }
.hint { color: var(--muted, #53687f); font-size: .85rem; }
.dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding: 12px 22px 18px;
  border-top: 1px solid var(--line, #dde4ed);
}
.secondary-button,
.primary-button {
  min-height: 52px;
  padding: 0 18px;
  border-radius: 12px;
  font-weight: 750;
  font-size: 1rem;
}
.secondary-button { border: 1px solid #cfdbea; background: white; }
.primary-button { border: none; background: var(--primary, #175cd3); color: white; }
.split .payment-column { gap: 10px; }
.split .payment-section { gap: 6px; padding: 10px; }
.split .payment-section h3 { display: none; }
.split .dialog-body { padding-block: 12px; }
.split .dialog-actions { padding-block: 10px; }
.split .dialog-head { padding-block: 9px; }
.split .summary-column { gap: 10px; }
.split .notice--error { margin-top: -3px; }
.vat-section { overflow-x: auto; }
@media (max-width: 720px) {
  .dialog-head, .dialog-body, .dialog-actions { padding-inline: 16px; }
  .dialog-body, .dialog-body:has(.cash-pad) { grid-template-columns: 1fr; }
  .dialog-actions { flex-direction: column-reverse; }
}
</style>
