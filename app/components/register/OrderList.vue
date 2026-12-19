<script setup lang="ts">
import { Minus, Plus, ShoppingBasket, X } from '@lucide/vue'
import { ref, watch } from 'vue'
import { formatEuro, type SaleLine } from '../../domain/register'

const props = defineProps<{
  lines: readonly SaleLine[]
  disabled?: boolean
}>()

const emit = defineEmits<{
  increment: [productId: string]
  decrement: [productId: string]
  remove: [productId: string]
}>()

const list = ref<HTMLElement>()

function revealLine(productId: string): void {
  const listElement = list.value
  if (!listElement) return
  const item = Array.from(listElement.children).find(
    child => (child as HTMLElement).dataset.productId === productId,
  ) as HTMLElement | undefined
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
  () => new Map(props.lines.map(line => [line.productId, line.quantity])),
  (_, previousQuantities) => {
    const changedLine = [...props.lines]
      .reverse()
      .find(line => previousQuantities.get(line.productId) !== line.quantity)
    if (changedLine) revealLine(changedLine.productId)
  },
  { flush: 'post' },
)
</script>

<template>
  <div v-if="!lines.length" class="empty-state">
    <span><ShoppingBasket :size="46" :stroke-width="1.6" /></span>
    <strong>Noch keine Artikel</strong>
    <p>Tippen Sie auf einen Artikel, um die Bestellung zu starten.</p>
  </div>

  <ul v-else ref="list" class="order-lines" aria-label="Bestellpositionen">
    <li
      v-for="line in lines"
      :key="line.productId"
      class="order-line"
      :data-product-id="line.productId"
    >
      <div class="line-top">
        <strong>{{ line.name }}</strong>
        <span>{{ formatEuro(line.unitPriceCents * line.quantity) }}</span>
      </div>
      <div class="line-bottom">
        <div class="qty-controls" role="group" :aria-label="`Menge ${line.name}`">
          <button
            type="button"
            :disabled="disabled || line.quantity <= 1"
            :aria-label="`Menge von ${line.name} verringern`"
            @click="emit('decrement', line.productId)"
          >
            <Minus :size="19" />
          </button>
          <strong aria-live="polite">{{ line.quantity }}</strong>
          <button
            type="button"
            :disabled="disabled"
            :aria-label="`Menge von ${line.name} erhöhen`"
            @click="emit('increment', line.productId)"
          >
            <Plus :size="19" />
          </button>
        </div>
        <span>à {{ formatEuro(line.unitPriceCents) }}</span>
        <button
          type="button"
          class="remove-button"
          :disabled="disabled"
          :aria-label="`${line.name} entfernen`"
          @click="emit('remove', line.productId)"
        >
          <X :size="20" />
        </button>
      </div>
    </li>
  </ul>
</template>

<style scoped>
.empty-state {
  flex: 1;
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
.empty-state strong { font-size: 1.18rem; }
.empty-state p { color: var(--muted); line-height: 1.45; max-width: 26ch; }
.order-lines {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 0 var(--spacing);
  margin: 0;
  list-style: none;
}
.order-line { padding: 14px 0; border-bottom: 1px solid var(--line); }
.order-line:last-child { border: none; }
.line-top, .line-bottom, .qty-controls {
  display: flex;
  align-items: center;
  gap: 10px;
}
.line-top {
  justify-content: space-between;
  align-items: baseline;
  font-size: 1.1rem;
  font-weight: 750;
}
.line-bottom { margin-top: 9px; }
.line-bottom span { font-size: .95rem; color: var(--muted); }
.qty-controls { gap: 0; }
.qty-controls strong { min-width: 36px; text-align: center; font-size: 1.1rem; }
button {
  display: grid;
  place-items: center;
  min-height: 44px;
  min-width: 44px;
  border: 1px solid #d5e0ed;
  border-radius: 10px;
  background: #f3f7fc;
}
button:disabled { opacity: .48; }
button.remove-button { margin-left: auto; margin-right: -6px; border: 0; color: var(--muted); background: white; }
.remove-button:hover:enabled { color: #b31f2a; background: #fff1f0; }
</style>
