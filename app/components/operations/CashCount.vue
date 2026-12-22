<script setup lang="ts">
import { computed, ref } from 'vue'
import { formatEuro } from '../../domain/register'
import NumPad from '../touch/NumPad.vue'
import { writeKey } from '../touch/input'
import type { CashCounts } from './types'

const props = defineProps<{ counts?: CashCounts, disabled?: boolean }>()
const emit = defineEmits<{ apply: [counts: CashCounts, total: number] }>()
const values = [50000, 20000, 10000, 5000, 2000, 1000, 500, 200, 100, 50, 20, 10, 5, 2, 1]
const dialog = ref<HTMLDialogElement>()
const active = ref<HTMLInputElement>()
const quantities = ref<Record<number, string>>({})
const quantityPattern = /^\d{0,8}$/
const total = computed(() => {
  let sum = 0
  for (const value of values) {
    const input = quantities.value[value] ?? ''
    if (!quantityPattern.test(input)) return null
    sum += Number(input) * value
  }
  return sum
})
function open() {
  quantities.value = Object.fromEntries(Object.entries(props.counts ?? {}).map(([k, v]) => [k, String(v)]))
  dialog.value?.showModal()
  dialog.value?.querySelector('input')?.focus()
}
function apply() {
  if (total.value === null) return
  const counts = Object.fromEntries(values.map(v => [v, Number(quantities.value[v] ?? 0)]))
  emit('apply', counts, total.value)
  dialog.value?.close()
}
</script>

<template>
  <button type="button" class="ui-button ui-secondary secondary-button count-open" :disabled="disabled" @click="open">Münzliste</button>
  <dialog ref="dialog" aria-label="Münzliste" @keydown.stop>
    <h3>Münzliste · Stückzahl</h3>
    <div class="count-body">
      <div class="counts">
        <label v-for="value in values" :key="value">
          {{ value >= 100 ? value / 100 + ' €' : value + ' ct' }}
          <input class="ui-field" v-model="quantities[value]" inputmode="numeric" :aria-invalid="!quantityPattern.test(quantities[value] ?? '')" data-inline-pad maxlength="8" placeholder="0"
            @focus="active = $event.target as HTMLInputElement">
        </label>
      </div>
      <NumPad integer @press="active && writeKey(active, $event)" />
    </div>
    <div class="count-footer">
      <strong>{{ total === null ? 'Stückzahlen prüfen' : formatEuro(total) }}</strong>
      <button class="ui-button ui-secondary" type="button" @click="dialog?.close()">Abbrechen</button>
      <button class="ui-button ui-primary" type="button" :disabled="total === null" @click="apply">Übernehmen</button>
    </div>
  </dialog>
</template>

<style scoped>
dialog { box-sizing: border-box; width: min(900px, 96vw); border-radius: 16px; border: 0; color: var(--ink, #122840); }
dialog::backdrop { background: #12284099; }
.count-body { display: grid; grid-template-columns: 1fr 240px; align-items: center; gap: 18px; margin-block: 16px; }
.counts { display: grid; grid-template: repeat(5, auto) / repeat(3, 1fr); grid-auto-flow: column; gap: 8px 20px; }
label, .count-footer { display: flex; align-items: center; gap: 8px; }
.counts input { width: 120px; margin-left: auto; text-align: right; }
strong { margin-right: auto; font-size: 1.3rem; }
</style>
