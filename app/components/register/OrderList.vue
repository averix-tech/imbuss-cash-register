<script setup lang="ts">
import { Lock, Minus, Pencil, Plus, ShoppingBasket, StickyNote, X } from '@lucide/vue'
import { ref, watch } from 'vue'
import {
  calculateLineTotalCents,
  formatEuro,
  type ProductExtra,
  type SaleLine,
} from '../../domain/register'

const props = defineProps<{
  lines: readonly SaleLine[]
  disabled?: boolean
  extrasIds?: ReadonlySet<string>
  historicalIds?: ReadonlySet<string>
}>()

const emit = defineEmits<{
  increment: [lineId: string]
  decrement: [lineId: string]
  remove: [lineId: string]
  edit: [lineId: string]
}>()

const list = ref<HTMLElement>()

function lineKey(line: SaleLine): string {
  const raw = line as Partial<SaleLine>
  return raw.lineId ?? line.productId
}

function lineExtras(line: SaleLine): ProductExtra[] {
  const raw = line as Partial<SaleLine>
  return Array.isArray(raw.extras) ? raw.extras : []
}

function lineNote(line: SaleLine): string {
  const raw = line as Partial<SaleLine>
  return typeof raw.note === 'string' ? raw.note : ''
}

function lineVatRate(line: SaleLine): number | null {
  const raw = line as Partial<SaleLine>
  return typeof raw.vatRate === 'number' ? raw.vatRate : null
}

function lineLabel(line: SaleLine): string {
  const parts: string[] = []
  const extras = lineExtras(line)
  if (extras.length > 0) {
    parts.push(extras.map(extra => extra.name).join(', '))
  }
  const note = lineNote(line).trim()
  if (note !== '') parts.push(`Notiz: ${note}`)
  return parts.length > 0 ? `${line.name} (${parts.join('; ')})` : line.name
}

function lineUnitCents(line: SaleLine): number {
  return lineExtras(line).reduce((sum, extra) => sum + extra.priceCents, line.unitPriceCents)
}

function lineTotalCents(line: SaleLine): number {
  const raw = line as Partial<SaleLine>
  if (
    raw.lineId === undefined
    || raw.extras === undefined
    || raw.note === undefined
    || raw.vatRate === undefined
  ) {
    return lineUnitCents(line) * line.quantity
  }
  return calculateLineTotalCents(line)
}

function revealLine(lineId: string): void {
  const listElement = list.value
  if (!listElement) return
  const children = Array.from(listElement.children) as HTMLElement[]
  const item = children.find(child => child.dataset.lineId === lineId)
  if (!item) return

  const listRect = listElement.getBoundingClientRect()
  const itemRect = item.getBoundingClientRect()
  if (itemRect.top < listRect.top) {
    listElement.scrollTop -= listRect.top - itemRect.top
  } else if (itemRect.bottom > listRect.bottom) {
    listElement.scrollTop += itemRect.bottom - listRect.bottom
  }
}

watch(
  () => new Map(props.lines.map(line => [lineKey(line), line.quantity])),
  (_, previousQuantities) => {
    if (!previousQuantities) return
    const changedLine = [...props.lines]
      .reverse()
      .find(line => previousQuantities.get(lineKey(line)) !== line.quantity)
    if (changedLine) revealLine(lineKey(changedLine))
  },
  { flush: 'post' },
)
</script>

<template>
  <div
    v-if="!lines.length"
    class="empty-state"
    :class="{ 'empty-state--locked': disabled }"
  >
    <span>
      <component :is="disabled ? Lock : ShoppingBasket" :size="46" :stroke-width="1.6" />
    </span>
    <strong>{{ disabled ? 'Kasse gesperrt' : 'Noch keine Artikel' }}</strong>
    <p v-if="disabled">
      Mit „Neue Bestellung“ können Sie weiterkassieren.
    </p>
    <p v-else>Tippen Sie auf einen Artikel, um die Bestellung zu starten.</p>
  </div>

  <ul v-else ref="list" class="order-lines" aria-label="Bestellpositionen">
    <li
      v-for="(line, index) in lines"
      :key="lineKey(line)"
      class="order-line"
      :data-line-id="lineKey(line)"
      :data-product-id="line.productId"
    >
      <strong v-if="line.bundleInstance && line.bundleInstance !== lines[index - 1]?.bundleInstance" class="bundle-title">{{ line.bundleName }}</strong>
      <div class="line-top">
        <div class="line-title">
          <strong>{{ line.name }}</strong>
          <span v-if="lineVatRate(line) !== null" class="vat-rate">
            {{ lineVatRate(line)?.toLocaleString('de-AT') }} % USt
          </span>
        </div>
        <span class="line-total">{{ formatEuro(lineTotalCents(line)) }}</span>
      </div>

      <ul v-if="lineExtras(line).length > 0" class="line-extras" aria-label="Extras">
        <li v-for="extra in lineExtras(line)" :key="extra.id">
          <Plus :size="13" aria-hidden="true" />
          <span>{{ extra.name }}</span>
          <span class="extra-price">
            {{ extra.priceCents === 0 ? 'kostenlos' : formatEuro(extra.priceCents) }}
          </span>
        </li>
      </ul>

      <p v-if="lineNote(line).trim()" class="line-note">
        <StickyNote :size="15" aria-hidden="true" />
        <span>Notiz: {{ lineNote(line) }}</span>
      </p>

      <p v-if="historicalIds?.has(line.lineId)" class="line-note">Geparkt zum ursprünglichen Preis</p>
      <div class="line-bottom">
        <div class="qty-controls" role="group" :aria-label="`Menge ${lineLabel(line)}`">
          <button
            type="button"
            :disabled="disabled || line.quantity <= 1"
            :aria-label="`Menge von ${lineLabel(line)} verringern`"
            @click="emit('decrement', lineKey(line))"
          >
            <Minus :size="19" />
          </button>
          <strong aria-live="polite">{{ line.quantity }}</strong>
          <button
            type="button"
            :disabled="disabled || historicalIds?.has(line.lineId)"
            :aria-label="`Menge von ${lineLabel(line)} erhöhen`"
            @click="emit('increment', lineKey(line))"
          >
            <Plus :size="19" />
          </button>
        </div>
        <span class="unit-price">à {{ formatEuro(lineUnitCents(line)) }}</span>
        <div class="line-actions">
          <button
            type="button"
            class="edit-button"
            :disabled="disabled"
            :aria-label="!line.bundleId && extrasIds?.has(line.productId) && !historicalIds?.has(line.lineId)
              ? `Extras für ${lineLabel(line)} bearbeiten` : `${lineLabel(line)} bearbeiten`"
            @click="emit('edit', lineKey(line))"
          >
            <span v-if="!line.bundleId && extrasIds?.has(line.productId) && !historicalIds?.has(line.lineId)">Extras</span>
            <Pencil v-else :size="18" />
          </button>
          <button
            type="button"
            class="remove-button"
            :disabled="disabled"
            :aria-label="`${lineLabel(line)} entfernen`"
            @click="emit('remove', lineKey(line))"
          >
            <X :size="20" />
          </button>
        </div>
      </div>
    </li>
  </ul>
</template>

<style scoped>
.empty-state {
  /* Basis 0: Hinweise und Hauptaktion darunter haben Vorrang, der Leerzustand schrumpft. */
  flex: 1 1 0;
  min-height: 0;
  overflow: hidden;
  container-type: size;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
  padding: 10px;
  gap: 7px;
}
.empty-state span {
  display: grid;
  place-items: center;
  width: 88px;
  height: 88px;
  border-radius: 50%;
  color: #6381a5;
  background: #edf3fa;
  margin-bottom: 10px;
}
.empty-state--locked span {
  color: #8a5a12;
  background: #fff2d9;
}
.empty-state strong { font-size: 1.18rem; }
@media (max-height: 720px) {
  .empty-state { gap: 4px; padding: 6px; }
  .empty-state span { width: 56px; height: 56px; margin-bottom: 2px; }
  .empty-state span svg { width: 30px; height: 30px; }
}
/* Wenig Platz: lieber Teile ausblenden als mitten im Text abschneiden. */
@container (max-height: 190px) {
  .empty-state span, .empty-state p { display: none; }
}
@container (max-height: 44px) {
  .empty-state strong { display: none; }
}
.empty-state p { color: var(--muted, #53687f); line-height: 1.45; max-width: 28ch; }
.order-lines {
  flex: 1 1 0;
  /* Mindestens eine Position bleibt sichtbar und scrollbar, auch bei vielen Hinweisen. */
  min-height: 96px;
  overflow-y: auto;
  padding: 0 var(--spacing, 18px);
  margin: 0;
  list-style: none;
}
.order-line {
  padding: clamp(7px, 2.5vh - 9px, 14px) 0;
  border-bottom: 1px solid var(--line, #dde4ed);
}
.order-line:last-child { border: none; }
.line-top, .line-bottom, .qty-controls {
  display: flex;
  align-items: center;
  gap: 10px;
}
.bundle-title { display: block; padding: 6px; background: #eaf2ff; color: #164eb2; border-radius: 6px; }
.line-top {
  justify-content: space-between;
  align-items: baseline;
  font-size: 1.1rem;
  font-weight: 750;
}
.line-title {
  display: flex;
  align-items: baseline;
  flex-wrap: wrap;
  gap: 8px;
  min-width: 0;
}
.line-title strong { overflow-wrap: anywhere; }
.vat-rate {
  font-size: .78rem;
  font-weight: 650;
  color: var(--muted, #53687f);
}
.line-total { white-space: nowrap; font-weight: 800; }
.line-extras {
  list-style: none;
  margin: 8px 0 0;
  padding: 0;
  display: flex;
  flex-wrap: wrap;
  gap: 5px 12px;
  color: var(--muted, #53687f);
  font-size: .9rem;
}
.line-extras li {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 3px 8px;
  border-radius: 8px;
  background: #f0f5fb;
}
.line-extras svg { color: #175cd3; flex: none; }
.extra-price { font-weight: 650; color: var(--ink, #122840); }
.line-note {
  display: flex;
  align-items: flex-start;
  gap: 6px;
  margin-top: 8px;
  padding: 6px 9px;
  border-radius: 8px;
  background: #fff7e3;
  color: #6b4700;
  font-size: .9rem;
  font-weight: 600;
  line-height: 1.35;
  overflow-wrap: anywhere;
}
.line-note svg { flex: none; margin-top: 1px; }
.line-bottom { margin-top: 9px; flex-wrap: wrap; gap: 4px; }
button.edit-button { min-width: 52px; min-height: 52px; font-weight: 700; font-size: .9rem; padding: 0 4px; }
.unit-price { font-size: .86rem; color: var(--muted, #53687f); }
.qty-controls { gap: 0; }
.qty-controls strong { min-width: 36px; text-align: center; font-size: 1.1rem; }
.line-actions {
  margin-left: auto;
  display: flex;
  align-items: center;
  gap: 2px;
}
button {
  display: grid;
  place-items: center;
  min-height: 44px;
  min-width: 44px;
  border: 1px solid #d5e0ed;
  border-radius: 10px;
  background: #f3f7fc;
  color: var(--ink, #122840);
  font: inherit;
  cursor: pointer;
  touch-action: manipulation;
}
button:disabled { opacity: .48; cursor: default; }
button:focus-visible { outline: 3px solid var(--primary, #175cd3); outline-offset: 2px; }
button.edit-button,
button.remove-button {
  border: 0;
  color: var(--muted, #53687f);
  background: white;
}
.edit-button:hover:enabled { color: #164eb2; background: #edf4ff; }
.remove-button:hover:enabled { color: #b31f2a; background: #fff1f0; }
</style>
