<script setup lang="ts">
import { computed, ref } from 'vue'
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
const ruleError = computed(() => {
  const prompt = path.value === 'dialog' ? 'Bitte unter „Ausgabe“ zu „Direkt (Windows)“ wechseln und ' : 'Bitte '
  if (automatic.value === 'fromAmount' && !parseEuroToCents(minimum.value)) return prompt + 'einen gültigen Betrag größer als 0 eingeben.'
  if (automatic.value === 'byMethod' && !cash.value && !card.value) return prompt + 'mindestens eine Zahlungsart auswählen.'
  return ''
})
function save() {
  if (props.busy || ruleError.value) return
  emit('save', { ...props.settings, receiptPrint: path.value, automatic: automatic.value, cash: cash.value,
    card: card.value, minCents: parseEuroToCents(minimum.value) ?? 0, kitchen: kitchen.value })
}
</script>

<template>
  <form class="card print-settings" @submit.prevent="save">
    <h3>Bondruck</h3>
    <label>Ausgabe
      <select class="ui-select" v-model="path" :aria-describedby="ruleError ? 'print-rule-error' : undefined">
        <option value="dialog">Druckdialog</option><option value="direct">Direkt (Windows)</option>
      </select>
    </label>
    <template v-if="path === 'direct'">
      <label>Kundenbeleg
        <select class="ui-select" v-model="automatic">
          <option value="always">Bei jedem Verkauf</option><option value="never">Nie automatisch</option>
          <option value="fromAmount">Ab Betrag</option><option value="byMethod">Nach Zahlungsart</option>
        </select>
      </label>
      <label v-if="automatic === 'fromAmount'">Ab Betrag in Euro <input class="ui-field" v-model="minimum" :aria-invalid="!!ruleError" inputmode="decimal"></label>
      <div v-if="automatic === 'byMethod'" role="group" aria-label="Zahlungsarten"
        :aria-invalid="!!ruleError" :aria-describedby="ruleError ? 'print-rule-error' : undefined">
        <label class="ui-choice"><input class="ui-check" v-model="cash" type="checkbox"> Bar</label>
        <label class="ui-choice"><input class="ui-check" v-model="card" type="checkbox"> Karte</label>
      </div>
      <label>Küchenbon
        <select class="ui-select" v-model="kitchen"><option value="never">Nie automatisch</option><option value="always">Bei jedem Verkauf</option></select>
      </label>
    </template>
    <p v-if="ruleError" id="print-rule-error" class="field-error" role="alert">
      {{ ruleError }}
    </p>
    <button class="ui-button ui-primary" :disabled="busy || !!ruleError">
      Bondruck speichern
    </button>
  </form>
</template>

<style scoped>
.card.print-settings { display: grid; grid-template-columns: repeat(auto-fit, minmax(195px, 1fr)); gap: 12px; align-items: end; }
h3, .field-error, button { grid-column: 1 / -1; }
label:not(.ui-choice) { display: grid; min-width: 0; gap: 4px; }
.print-settings div { display: flex; gap: 8px; }
.print-settings [aria-invalid="true"] .ui-choice { border-color: #d92d20; background: #fff6f5; }
.print-settings .ui-choice { flex: 1; padding-inline: 8px; }
</style>
