<script setup lang="ts">
import { Check, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { BUTTON_ART_KEYS, type ButtonArt } from '../../domain/catalog'
import { formatEuro } from '../../domain/register'
import ProductArt from '../register/ProductArt.vue'
import { ART_LABELS, resolveArtKey } from './productArt'

/**
 * Galerie zur manuellen Wahl des Tastensymbols. Jede Auswahl wird sofort
 * gemeldet (Vorschau aktualisiert sich), „Abbrechen“ stellt den Wert beim
 * Öffnen wieder her. Gespeichert wird erst mit dem Sortiment.
 */
const props = defineProps<{
  productId: string
  name: string
  label: string
  priceCents: number
  openPrice?: boolean
  modelValue: ButtonArt
  /** Stil der Kassentaste (Farbvariablen --tile, --border, --accent). */
  toneStyle: Record<string, string>
}>()

const emit = defineEmits<{
  'update:modelValue': [art: ButtonArt]
  'close': []
}>()

const root = ref<HTMLElement>()
const grid = ref<HTMLElement>()
const initial = props.modelValue

const options = computed(() => {
  const auto = resolveArtKey(props.productId, props.name)
  return [
    { value: 'auto' as ButtonArt, label: 'Automatisch', hint: auto === 'monogram' ? 'Anfangsbuchstabe' : `nach Name: ${ART_LABELS[auto]}` },
    ...BUTTON_ART_KEYS.map(key => ({ value: key as ButtonArt, label: ART_LABELS[key], hint: '' })),
  ]
})

function choose(value: ButtonArt): void {
  if (value !== props.modelValue) emit('update:modelValue', value)
}

function cancel(): void {
  if (props.modelValue !== initial) emit('update:modelValue', initial)
  emit('close')
}

function radios(): HTMLButtonElement[] {
  return Array.from(grid.value?.querySelectorAll<HTMLButtonElement>('[role="radio"]') ?? [])
}

function columns(): number {
  if (!grid.value) return 1
  const template = getComputedStyle(grid.value).gridTemplateColumns
  const count = template ? template.split(' ').filter(Boolean).length : 0
  return Math.max(count, 1)
}

/** Pfeiltasten bewegen und wählen wie in einer Radiogruppe, Pos1/Ende springen. */
function onGridKeydown(event: KeyboardEvent): void {
  const items = radios()
  const index = items.findIndex(item => item === document.activeElement)
  if (index < 0) return
  const width = columns()
  const step: Record<string, number> = {
    ArrowRight: 1, ArrowLeft: -1, ArrowDown: width, ArrowUp: -width,
  }
  let next: number
  if (event.key in step) next = Math.min(Math.max(index + step[event.key]!, 0), items.length - 1)
  else if (event.key === 'Home') next = 0
  else if (event.key === 'End') next = items.length - 1
  else return
  event.preventDefault()
  const value = options.value[next]?.value
  if (value === undefined) return
  choose(value)
  items[next]?.focus()
}

/**
 * Escape bricht nur die Galerie ab. Fensterweit, damit es auch wirkt, wenn
 * der Fokus nach einem Tipp auf eine freie Fläche nicht mehr auf einer
 * Schaltfläche liegt.
 */
function onWindowKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.preventDefault()
  event.stopPropagation()
  if (!event.repeat) cancel()
}

/** Tab bleibt im Dialog. */
function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Tab' || !root.value) return
  const focusable = Array.from(root.value.querySelectorAll<HTMLElement>('button'))
    .filter(element => element.tabIndex >= 0 && !element.hasAttribute('disabled'))
  const first = focusable[0]
  const last = focusable[focusable.length - 1]
  if (!first || !last) return
  if (event.shiftKey && (document.activeElement === first || document.activeElement === root.value)) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && document.activeElement === last) {
    event.preventDefault()
    first.focus()
  }
}

onMounted(() => {
  window.addEventListener('keydown', onWindowKeydown)
  nextTick(() => grid.value?.querySelector<HTMLElement>('[aria-checked="true"]')?.focus())
})

onUnmounted(() => window.removeEventListener('keydown', onWindowKeydown))
</script>

<template>
  <div class="gallery-backdrop" @click.self="cancel">
    <section
      ref="root"
      class="gallery"
      role="dialog"
      aria-modal="true"
      aria-labelledby="symbol-gallery-title"
      tabindex="-1"
      @keydown="onKeydown"
    >
      <header class="gallery-head">
        <div>
          <h3 id="symbol-gallery-title">Symbol wählen</h3>
          <p class="gallery-sub">Für „{{ label }}“. Wird mit dem Sortiment gespeichert.</p>
        </div>
        <div class="gallery-preview" :style="toneStyle" aria-hidden="true">
          <span class="gp-name">{{ label }}</span>
          <span class="gp-price">{{ openPrice ? 'Freier Preis' : formatEuro(priceCents) }}</span>
          <ProductArt class="gp-art" :product-id="productId" :name="name" :art="modelValue" />
        </div>
      </header>

      <div
        ref="grid"
        class="symbol-grid"
        role="radiogroup"
        aria-labelledby="symbol-gallery-title"
        @keydown="onGridKeydown"
      >
        <button
          v-for="option in options"
          :key="option.value"
          type="button"
          role="radio"
          class="symbol-option"
          :class="{ auto: option.value === 'auto' }"
          :data-art="option.value"
          :aria-checked="modelValue === option.value"
          :tabindex="modelValue === option.value ? 0 : -1"
          @click="choose(option.value)"
        >
          <span class="symbol-art" aria-hidden="true">
            <ProductArt
              :product-id="option.value === 'auto' ? productId : option.value"
              :name="option.value === 'auto' ? name : undefined"
              :art="option.value"
            />
          </span>
          <span class="symbol-label">{{ option.label }}</span>
          <span v-if="option.hint" class="symbol-hint">{{ option.hint }}</span>
          <span v-if="modelValue === option.value" class="symbol-check" aria-hidden="true">
            <Check :size="16" :stroke-width="3" />
          </span>
        </button>
      </div>

      <footer class="gallery-actions">
        <button type="button" class="secondary-button gallery-cancel" @click="cancel">
          <X :size="19" aria-hidden="true" /> Abbrechen
        </button>
        <button type="button" class="primary-button gallery-done" @click="emit('close')">
          <Check :size="19" aria-hidden="true" /> Übernehmen
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.gallery-backdrop {
  position: absolute;
  inset: 0;
  z-index: 3;
  display: grid;
  grid-template: minmax(0, 1fr) / minmax(0, 1fr);
  place-items: center;
  padding: 16px;
  background: rgb(18 40 64 / .45);
}
.gallery {
  outline: none;
  display: flex;
  flex-direction: column;
  gap: 14px;
  width: min(824px, 100%);
  max-height: 100%;
  padding: 20px;
  border-radius: 18px;
  background: white;
  box-shadow: 0 20px 60px rgb(18 40 64 / .28);
}
.gallery-head { display: flex; align-items: center; justify-content: space-between; gap: 16px; }
.gallery-head h3 { margin: 0; font-size: 1.25rem; }
.gallery-sub { margin: 4px 0 0; color: var(--muted, #53687f); font-size: .9rem; overflow-wrap: anywhere; }
.gallery-preview {
  /* Name und Illustration teilen sich die erste Zeile, der Preis hat die
     ganze zweite Zeile: auch 1.000.000,00 € bleibt frei lesbar. */
  flex: none;
  display: grid;
  grid-template-columns: minmax(0, 1fr) 40px;
  align-content: center;
  align-items: center;
  column-gap: 8px;
  row-gap: 2px;
  width: 190px;
  min-height: 72px;
  padding: 8px 12px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--tile);
}
.gp-name { grid-area: 1 / 1; font-weight: 750; line-height: 1.12; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.gp-art { grid-area: 1 / 2; width: 40px; height: 40px; }
.gp-price { grid-area: 2 / 1 / 3 / 3; color: var(--accent); font-weight: 700; white-space: nowrap; }

.symbol-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(118px, 1fr));
  gap: 8px;
  min-height: 0;
  overflow-y: auto;
  padding: 4px;
}
.symbol-option {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  min-height: 112px;
  overflow-wrap: anywhere;
  padding: 10px 6px 8px;
  border: 1px solid #d5e0ed;
  border-radius: 13px;
  background: #f6f8fb;
  font: inherit;
  text-align: center;
  color: inherit;
  cursor: pointer;
  touch-action: manipulation;
  -webkit-tap-highlight-color: transparent;
}
.symbol-option.auto { border-style: dashed; }
.symbol-option[aria-checked="true"] {
  border-color: var(--primary, #175cd3);
  background: #e9f2ff;
  box-shadow: 0 0 0 2px var(--primary, #175cd3);
}
.symbol-option:focus-visible { outline: 3px solid var(--primary, #175cd3); outline-offset: 3px; }
.symbol-art { display: block; width: 54px; height: 54px; }
.symbol-art svg { width: 100%; height: 100%; }
.symbol-label { font-size: .9rem; font-weight: 750; line-height: 1.15; }
.symbol-hint { color: var(--muted, #53687f); font-size: .76rem; font-weight: 650; line-height: 1.15; }
.symbol-check {
  position: absolute;
  top: 6px;
  right: 6px;
  display: grid;
  place-items: center;
  width: 24px;
  height: 24px;
  border-radius: 50%;
  background: var(--primary, #175cd3);
  color: white;
}
.gallery-actions { display: flex; justify-content: flex-end; gap: 8px; }
.gallery-actions button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 48px;
  padding: 0 18px;
  border-radius: 12px;
  font: inherit;
  font-weight: 750;
  cursor: pointer;
  touch-action: manipulation;
}
.gallery-actions button:focus-visible { outline: 3px solid var(--primary, #175cd3); outline-offset: 2px; }
.primary-button { border: none; background: var(--primary, #175cd3); color: white; }
.secondary-button { border: 1px solid #cfdbea; background: white; color: inherit; }
@media (max-width: 600px) {
  .gallery-head { flex-direction: column; align-items: stretch; }
  .gallery-preview { width: 100%; }
}
</style>
