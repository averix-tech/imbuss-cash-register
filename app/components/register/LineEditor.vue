<script setup lang="ts">
import { Check, Plus, StickyNote, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  calculateLineTotalCents,
  formatEuro,
  MAX_NOTE_LENGTH,
  type ProductExtra,
  type SaleLine,
} from '../../domain/register'
import { formatVatRate, type Product } from '../../domain/catalog'
import type { LineUpdate } from './types'

const props = defineProps<{
  line: SaleLine
  historical?: boolean
  product?: Product
  availableExtras?: readonly ProductExtra[]
  busy?: boolean
  error?: string
}>()

const emit = defineEmits<{
  save: [update: LineUpdate]
  cancel: []
}>()

const dialog = ref<HTMLElement>()
const selectedIds = ref<string[]>(props.line.extras.map(extra => extra.id))
const note = ref(props.line.note)

const options = computed<ProductExtra[]>(() => {
  const result = (props.availableExtras ?? props.line.extras).map(extra => ({ ...extra }))
  for (const extra of props.line.extras) {
    if (!result.some(entry => entry.id === extra.id)) result.push({ ...extra })
  }
  return result
})

const selectedExtras = computed<ProductExtra[]>(() =>
  selectedIds.value
    .map(id => options.value.find(extra => extra.id === id))
    .filter((extra): extra is ProductExtra => extra !== undefined),
)

const previewTotalCents = computed(() =>
  calculateLineTotalCents({ ...props.line, extras: selectedExtras.value }),
)

const unitPriceCents = computed(() =>
  selectedExtras.value.reduce((sum, extra) => sum + extra.priceCents, props.line.unitPriceCents),
)

function isSelected(extraId: string): boolean {
  return selectedIds.value.includes(extraId)
}

function toggleExtra(extra: ProductExtra): void {
  if (props.busy) return
  if (isSelected(extra.id)) {
    selectedIds.value = selectedIds.value.filter(id => id !== extra.id)
  } else {
    selectedIds.value = [...selectedIds.value, extra.id]
  }
}

function cancel(): void {
  if (props.busy) return
  emit('cancel')
}

function save(): void {
  if (props.busy) return
  emit('save', {
    lineId: props.line.lineId,
    extras: selectedExtras.value.map(extra => ({ ...extra })),
    note: note.value,
  })
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Escape') {
    event.stopPropagation()
    cancel()
  }
}

watch(() => props.line.lineId, () => {
  selectedIds.value = props.line.extras.map(extra => extra.id)
  note.value = props.line.note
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
      class="dialog-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="line-editor-title"
      tabindex="-1"
    >
      <header class="dialog-head">
        <div>
          <p class="eyebrow">Position bearbeiten</p>
          <h2 id="line-editor-title">{{ line.name }}</h2>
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
        <p class="line-meta">
          Grundpreis {{ formatEuro(line.unitPriceCents) }} · Menge {{ line.quantity }}
        </p>

        <section class="section" aria-labelledby="line-editor-extras">
          <h3 id="line-editor-extras">Extras</h3>
          <p v-if="historical" class="muted">
            Geparkte Position aus einem früheren Sortiment. Preis, USt und Extras bleiben erhalten.
          </p>
          <p v-else-if="product?.vatRateWithExtras && product.vatRateWithExtras !== product.vatRate" class="muted">
            Ohne Extras {{ formatVatRate(product.vatRate) }} USt · Mit Extras {{ formatVatRate(product.vatRateWithExtras) }} USt
          </p>
          <p v-if="options.length === 0" class="muted">
            Für diesen Artikel sind keine Extras hinterlegt.
          </p>
          <div v-else class="extra-list">
            <button
              v-for="extra in options"
              :key="extra.id"
              type="button"
              class="extra-option"
              :class="{ selected: isSelected(extra.id) }"
              :aria-pressed="isSelected(extra.id)"
              :disabled="busy || historical"
              @click="toggleExtra(extra)"
            >
              <span class="extra-check" aria-hidden="true">
                <Check v-if="isSelected(extra.id)" :size="18" :stroke-width="3" />
                <Plus v-else :size="18" />
              </span>
              <span class="extra-name">{{ extra.name }}</span>
              <span class="extra-price">
                {{ extra.priceCents === 0 ? 'kostenlos' : `+ ${formatEuro(extra.priceCents)}` }}
              </span>
            </button>
          </div>
        </section>

        <section class="section" aria-labelledby="line-editor-note-label">
          <label id="line-editor-note-label" for="line-editor-note">
            <StickyNote :size="17" aria-hidden="true" /> Notiz zur Position
          </label>
          <textarea
            id="line-editor-note"
            v-model="note"
            :maxlength="MAX_NOTE_LENGTH"
            :disabled="busy"
            rows="2"
            placeholder="z. B. ohne Zwiebel, scharf, gut durch"
          />
          <span class="counter">{{ note.length }} / {{ MAX_NOTE_LENGTH }}</span>
        </section>

        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>

        <dl class="preview" aria-live="polite">
          <div>
            <dt>Einzelpreis mit Extras</dt>
            <dd>{{ formatEuro(unitPriceCents) }}</dd>
          </div>
          <div>

            <dt>Neue Positionssumme</dt>
            <dd class="preview-total">{{ formatEuro(previewTotalCents) }}</dd>
          </div>
        </dl>
      </div>

      <footer class="dialog-actions">
        <button type="button" class="secondary-button cancel-button" :disabled="busy" @click="cancel">
          Abbrechen
        </button>
        <button type="button" class="primary-button save-button" :disabled="busy" @click="save">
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
  padding: 18px 22px;
  display: flex;
  flex-direction: column;
  gap: 16px;
}
.line-meta { color: var(--muted, #53687f); font-size: .95rem; }
.section { display: flex; flex-direction: column; gap: 8px; }
h3 { font-size: 1rem; }
.section label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: .95rem;
  font-weight: 700;
}
.muted { color: var(--muted, #53687f); font-size: .92rem; }
.extra-list {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(min(210px, 100%), 1fr));
  gap: 8px;
}
button {
  font: inherit;
  color: inherit;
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
  min-width: 48px;
  min-height: 48px;
  border: 1px solid #d5e0ed;
  border-radius: 12px;
  background: #f5f8fc;
}
.extra-option {
  display: flex;
  align-items: center;
  gap: 9px;
  min-width: 0;
  overflow: hidden;
  min-height: 52px;
  padding: 8px 12px;
  text-align: left;
  border: 1px solid #d5e0ed;
  border-radius: 12px;
  background: #f8fafd;
}
.extra-option.selected {
  border-color: #175cd3;
  background: #eaf2ff;
  box-shadow: inset 0 0 0 1px #175cd3;
}
.extra-check {
  display: grid;
  place-items: center;
  width: 28px;
  height: 28px;
  flex: none;
  border-radius: 8px;
  background: white;
  border: 1px solid #cfdbea;
  color: #175cd3;
}
.extra-option.selected .extra-check {
  background: #175cd3;
  border-color: #175cd3;
  color: white;
}
.extra-name {
  flex: 1 1 auto;
  min-width: 0;
  font-weight: 700;
  line-height: 1.2;
  overflow-wrap: anywhere;
  hyphens: auto;
}
.extra-price {
  flex: none;
  margin-left: auto;
  color: var(--muted, #53687f);
  font-size: .9rem;
  font-weight: 650;
  white-space: nowrap;
}
textarea {
  width: 100%;
  min-height: 76px;
  padding: 11px 12px;
  border: 1px solid #cfdbea;
  border-radius: 12px;
  background: #fbfcfe;
  color: inherit;
  font: inherit;
  resize: vertical;
  user-select: text;
  -webkit-user-select: text;
}
.counter {
  align-self: flex-end;
  color: var(--muted, #53687f);
  font-size: .8rem;
}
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
.dialog-actions {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding: 14px 22px 20px;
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
.secondary-button {
  border: 1px solid #cfdbea;
  background: white;
}
.primary-button {
  border: none;
  background: var(--primary, #175cd3);
  color: white;
}
@media (max-width: 520px) {
  .dialog-head, .dialog-body, .dialog-actions { padding-inline: 16px; }
  .dialog-actions { flex-direction: column-reverse; }
}
</style>
