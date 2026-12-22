<script setup lang="ts">
import { Percent, ReceiptText, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import {
  calculateFixedDiscount,
  calculatePercentageDiscount,
  formatEuro,
  MAX_NOTE_LENGTH,
} from '../../domain/register'
import { centsToEuroInput, parseEuroToCents } from './euro'
import type { OrderOptionsValue } from './types'

type DiscountMode = 'none' | 'percent' | 'fixed'

const props = defineProps<{
  note: string
  discountCents: number
  subtotalCents: number
  disabled?: boolean
  busy?: boolean
  error?: string
}>()

const emit = defineEmits<{
  save: [value: OrderOptionsValue]
  cancel: []
}>()

const dialog = ref<HTMLElement>()
const euroField = ref<HTMLInputElement>()
const noteInput = ref(props.note)
const mode = ref<DiscountMode>(props.discountCents > 0 ? 'fixed' : 'none')
const percentInput = ref('')
const euroInput = ref(props.discountCents > 0 ? centsToEuroInput(props.discountCents) : '')

const locked = computed(() => props.disabled === true || props.busy === true)

function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : 'Rabatt konnte nicht berechnet werden.'
}

const calculation = computed<{ discountCents: number, error: string }>(() => {
  if (mode.value === 'none') return { discountCents: 0, error: '' }
  if (!Number.isSafeInteger(props.subtotalCents) || props.subtotalCents < 0) {
    return { discountCents: 0, error: 'Bestellwert ist ungültig.' }
  }
  if (mode.value === 'percent') {
    const raw = percentInput.value.trim()
    if (raw === '') {
      return { discountCents: 0, error: 'Bitte geben Sie einen Prozentsatz ein.' }
    }
    if (!/^\d+$/.test(raw)) {
      return { discountCents: 0, error: 'Bitte geben Sie einen ganzen Prozentsatz von 0 bis 99 ein.' }
    }
    if (BigInt(raw) > 99n) {
      return { discountCents: 0, error: 'Der Rabatt darf höchstens 99 Prozent betragen.' }
    }
    try {
      const discountCents = calculatePercentageDiscount(props.subtotalCents, Number(raw))
      return { discountCents, error: '' }
    } catch (error) {
      return { discountCents: 0, error: errorMessage(error) }
    }
  }
  if (euroInput.value.trim() === '') {
    return { discountCents: 0, error: 'Bitte geben Sie einen Eurobetrag ein.' }
  }
  const cents = parseEuroToCents(euroInput.value)
  if (cents === null) {
    return {
      discountCents: 0,
      error: 'Bitte geben Sie einen gültigen Eurobetrag mit höchstens zwei Nachkommastellen und ohne Leerzeichen im Betrag ein.',
    }
  }
  if (cents === props.discountCents && cents > 0 && cents >= props.subtotalCents) {
    return {
      discountCents: 0,
      error: `Der Rabatt muss kleiner als ${formatEuro(props.subtotalCents)} sein. Bitte den Betrag verringern oder „Kein Rabatt“ wählen.`,
    }
  }
  try {
    return { discountCents: calculateFixedDiscount(props.subtotalCents, cents), error: '' }
  } catch (error) {
    return { discountCents: 0, error: errorMessage(error) }
  }
})

const previewTotalCents = computed(() =>
  calculation.value.error === ''
    ? props.subtotalCents - calculation.value.discountCents
    : null,
)

function selectMode(nextMode: DiscountMode): void {
  if (locked.value) return
  mode.value = nextMode
}

function setPercentPreset(percent: number): void {
  if (locked.value) return
  mode.value = 'percent'
  percentInput.value = String(percent)
}

function cancel(): void {
  if (props.busy) return
  emit('cancel')
}

function save(): void {
  if (locked.value || calculation.value.error !== '') return
  emit('save', {
    note: noteInput.value,
    discountCents: calculation.value.discountCents,
  })
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.stopPropagation()
    cancel()
  }
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  nextTick(() => {
    if (euroField.value && calculation.value.error && !locked.value) {
      euroField.value.focus()
      euroField.value.select()
      euroField.value.scrollIntoView?.({ block: 'center' })
    } else dialog.value?.focus()
  })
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
      role="dialog"
      aria-modal="true"
      aria-labelledby="order-options-title"
      tabindex="-1"
    >
      <header class="dialog-head">
        <div>
          <p class="eyebrow">Bestellung</p>
          <h2 id="order-options-title">Notiz und Rabatt</h2>
        </div>
        <button
          type="button"
          class="icon-button"
          :disabled="busy"
          aria-label="Dialog schließen"
          @click="cancel"
        >
          <X :size="22" />
        </button>
      </header>

      <div class="dialog-body">
        <section class="section" aria-labelledby="order-options-note-label">
          <label id="order-options-note-label" for="order-options-note">
            <ReceiptText :size="17" aria-hidden="true" /> Bestellnotiz
          </label>
          <textarea
            id="order-options-note"
            v-model="noteInput"
            :maxlength="MAX_NOTE_LENGTH"
            :disabled="locked"
            rows="2"
            placeholder="z. B. Abholung 12:30, Tisch 4, ohne Besteck"
          />
          <span class="counter">{{ noteInput.length }} / {{ MAX_NOTE_LENGTH }}</span>
        </section>

        <section class="section" aria-labelledby="order-options-discount-label">
          <h3 id="order-options-discount-label">
            <Percent :size="17" aria-hidden="true" /> Rabatt
          </h3>
          <div class="mode-switch" role="group" aria-label="Rabattart">
            <button
              type="button"
              data-mode="none"
              :class="{ active: mode === 'none' }"
              :aria-pressed="mode === 'none'"
              :disabled="locked"
              @click="selectMode('none')"
            >
              Kein Rabatt
            </button>
            <button
              type="button"
              data-mode="percent"
              :class="{ active: mode === 'percent' }"
              :aria-pressed="mode === 'percent'"
              :disabled="locked"
              @click="selectMode('percent')"
            >
              Prozent
            </button>
            <button
              type="button"
              data-mode="fixed"
              :class="{ active: mode === 'fixed' }"
              :aria-pressed="mode === 'fixed'"
              :disabled="locked"
              @click="selectMode('fixed')"
            >
              Euro
            </button>
          </div>

          <div v-if="mode === 'percent'" class="input-area">
            <label for="order-options-percent">Rabatt in Prozent</label>
            <div class="input-row">
              <input
                id="order-options-percent"
                class="ui-field"
                :aria-invalid="!!calculation.error"
                v-model="percentInput"
                type="text"
                inputmode="numeric"
                autocomplete="off"
                placeholder="z. B. 10"
                :disabled="locked"
              >
              <span class="suffix">%</span>
            </div>
            <div class="quick-row" role="group" aria-label="Rabatt-Voreinstellungen">
              <button
                v-for="preset in [5, 10, 20]"
                :key="preset"
                type="button"
                class="quick-button"
                :disabled="locked"
                :aria-label="`Rabatt ${preset} Prozent`"
                @click="setPercentPreset(preset)"
              >
                {{ preset }} %
              </button>
            </div>
          </div>

          <div v-if="mode === 'fixed'" class="input-area">
            <label for="order-options-euro">Rabatt in Euro</label>
            <div class="input-row">
              <input
                id="order-options-euro"
                class="ui-field"
                :aria-invalid="!!calculation.error"
                ref="euroField"
                v-model="euroInput"
                type="text"
                inputmode="decimal"
                placeholder="z. B. 1,50"
                :disabled="locked"
              >
              <span class="suffix">€</span>
            </div>
            <p class="hint">Kommaeingabe mit höchstens zwei Nachkommastellen.</p>
          </div>
        </section>

      </div>

      <div class="dialog-summary">
        <p v-if="calculation.error" class="notice notice--error" role="alert">{{ calculation.error }}</p>
        <p v-else-if="mode === 'percent'" class="hint percent-hint" role="note">
          Der Rabatt von {{ formatEuro(calculation.discountCents) }} wird als fester Eurobetrag gespeichert und bleibt bei späteren Mengenänderungen unverändert.
        </p>
        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>
        <dl class="preview" aria-live="polite">
          <div>
            <dt>Zwischensumme</dt>
            <dd>{{ formatEuro(subtotalCents) }}</dd>
          </div>
          <div>
            <dt>Rabatt</dt>
            <dd>{{ calculation.error === '' ? `- ${formatEuro(calculation.discountCents)}` : '—' }}</dd>
          </div>
          <div class="preview-total-row">
            <dt>Neue Gesamtsumme</dt>
            <dd class="preview-total">
              {{ previewTotalCents === null ? '—' : formatEuro(previewTotalCents) }}
            </dd>
          </div>
        </dl>
      </div>

      <footer class="dialog-actions">
        <button type="button" class="secondary-button" :disabled="busy" @click="cancel">
          Abbrechen
        </button>
        <button
          type="button"
          class="primary-button"
          :disabled="locked || calculation.error !== ''"
          @click="save"
        >
          {{ busy ? 'Wird gespeichert …' : 'Übernehmen' }}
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
  padding: 16px;
  background: rgb(18 40 64 / .48);
}
.dialog-card {
  width: min(560px, 100%);
  max-height: calc(100dvh - 32px);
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
.dialog-card * { box-sizing: border-box; }
.dialog-card :is(h2, h3, p, dl, dd) { margin: 0; }
.dialog-head {
  flex: 0 0 auto;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 20px 22px 14px;
  border-bottom: 1px solid var(--line, #dde4ed);
}
.eyebrow {
  margin-bottom: 3px !important;
  color: var(--muted, #53687f);
  font-size: .82rem;
  font-weight: 750;
  letter-spacing: .04em;
  text-transform: uppercase;
}
h2 { font-size: 1.35rem; letter-spacing: -.03em; }
.dialog-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 18px 22px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.section { display: flex; flex-direction: column; gap: 8px; }
h3 { display: flex; align-items: center; gap: 6px; font-size: 1rem; }
.section > label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: .95rem;
  font-weight: 700;
}
textarea {
  width: 100%;
  padding: 10px 12px;
  border: 1px solid #cfdbea;
  border-radius: 12px;
  background: #fbfcfe;
  color: inherit;
  font: inherit;
  user-select: text;
  -webkit-user-select: text;
}
textarea { min-height: 76px; resize: vertical; }
textarea:focus-visible,
input:focus-visible,
button:focus-visible {
  outline: 3px solid var(--primary, #175cd3);
  outline-offset: 2px;
}
.counter { align-self: flex-end; color: var(--muted, #53687f); font-size: .8rem; }
button {
  font: inherit;
  color: inherit;
  cursor: pointer;
  touch-action: manipulation;
}
button:disabled { cursor: default; opacity: .55; }
button.icon-button {
  display: grid;
  place-items: center;
  min-width: 48px;
  min-height: 48px;
  border: 1px solid #d5e0ed;
  border-radius: 12px;
  background: #f5f8fc;
}
.mode-switch {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 6px;
  padding: 4px;
  border-radius: 12px;
  background: #edf3fa;
}
.mode-switch button {
  min-height: 46px;
  border: none;
  border-radius: 9px;
  background: transparent;
  font-weight: 700;
}
.mode-switch button.active {
  background: white;
  color: #164eb2;
  box-shadow: 0 1px 4px #1a34541f;
}
.input-area { display: flex; flex-direction: column; gap: 6px; }
.input-area label { font-size: .9rem; font-weight: 650; color: var(--muted, #53687f); }
.input-row { display: flex; align-items: center; gap: 8px; }
.input-row input { flex: 1; text-align: right; font-size: 1.15rem; font-weight: 700; }
.suffix { font-size: 1.15rem; font-weight: 750; color: var(--muted, #53687f); }
.quick-row { display: flex; flex-wrap: wrap; gap: 6px; }
.quick-button {
  min-height: 44px;
  padding: 0 14px;
  border: 1px solid #cfdbea;
  border-radius: 10px;
  background: #f8fafd;
  font-weight: 700;
}
.hint { color: var(--muted, #53687f); font-size: .84rem; }
.notice { padding: 10px 12px; border-radius: 10px; font-size: .92rem; font-weight: 600; }
.notice--error { background: #ffebeb; color: #942627; }
.preview {
  padding: 12px 14px;
  border-radius: 12px;
  background: #f3f7fc;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.preview div { display: flex; justify-content: space-between; gap: 12px; }
.preview dt { color: var(--muted, #53687f); font-size: .92rem; }
.preview dd { font-weight: 700; text-align: right; }
.preview .preview-total { font-size: 1.25rem; font-weight: 800; }
.dialog-summary {
  flex: 0 0 auto;
  padding: 10px 22px 0;
  border-top: 1px solid var(--line, #dde4ed);
  background: white;
}
.dialog-summary p { padding-bottom: 6px; }
.dialog-summary + .dialog-actions { border-top: none; padding-top: 10px; }
.dialog-actions {
  flex: 0 0 auto;
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding: 14px 22px 20px;
  border-top: 1px solid var(--line, #dde4ed);
  background: white;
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
@media (max-width: 520px) {
  .dialog-head, .dialog-body, .dialog-summary, .dialog-actions { padding-inline: 16px; }
  .dialog-actions { flex-direction: column-reverse; }
}
</style>
