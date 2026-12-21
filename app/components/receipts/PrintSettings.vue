<script setup lang="ts">
import { ref } from 'vue'
import { centsToEuroInput, parseEuroToCents } from '../register/euro'
import type { Settings } from '../operations/types'

const props = defineProps<{ settings: Settings, busy: boolean }>()
const emit = defineEmits<{ save: [settings: Settings] }>()
const path = ref(props.settings.receiptPrint ?? 'dialog')
const automatic = ref(props.settings.automatic ?? 'always')
const cash = ref(props.settings.cash ?? false)
const card = ref(props.settings.card ?? false)
const minimum = ref(centsToEuroInput(props.settings.minCents ?? 0))
const kitchen = ref(props.settings.kitchen ?? 'never')
function save() {
  emit('save', { ...props.settings, receiptPrint: path.value, automatic: automatic.value, cash: cash.value,
    card: card.value, minCents: parseEuroToCents(minimum.value) ?? 0, kitchen: kitchen.value })
}
</script>

<template>
  <form class="card print-settings" @submit.prevent="save">
    <h3>Bondruck</h3>
    <label>Ausgabe
      <select v-model="path"><option value="dialog">Druckdialog</option><option value="direct">Direkt (Windows)</option></select>
    </label>
    <template v-if="path === 'direct'">
      <label>Kundenbeleg
        <select v-model="automatic">
          <option value="always">Bei jedem Verkauf</option><option value="never">Nie automatisch</option>
          <option value="fromAmount">Ab Betrag</option><option value="byMethod">Nach Zahlungsart</option>
        </select>
      </label>
      <label v-if="automatic === 'fromAmount'">Ab Betrag in Euro <input v-model="minimum" inputmode="decimal"></label>
      <div v-if="automatic === 'byMethod'">
        <label><input v-model="cash" type="checkbox"> Bar</label>
        <label><input v-model="card" type="checkbox"> Karte</label>
      </div>
      <label>Küchenbon
        <select v-model="kitchen"><option value="never">Nie automatisch</option><option value="always">Bei jedem Verkauf</option></select>
      </label>
    </template>
    <button class="primary-button" :disabled="busy || (automatic === 'fromAmount' && !parseEuroToCents(minimum)) || (automatic === 'byMethod' && !cash && !card)">
      Bondruck speichern
    </button>
  </form>
</template>

<style scoped>
.print-settings { display: flex; flex-wrap: wrap; gap: 12px; align-items: end; }
h3 { width: 100%; }
label { display: inline-flex; gap: 6px; align-items: center; flex-wrap: wrap; }
input, select { font: inherit; border: 1px solid #cfdbea; border-radius: 9px; padding: 8px; min-height: 52px; }
input[type=checkbox] { width: 24px; }
</style>
