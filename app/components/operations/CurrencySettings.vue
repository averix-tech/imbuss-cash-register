<script setup lang="ts">
import { computed, ref } from 'vue'
import { parseRate, rateText } from '../../domain/currency'
import type { Settings } from './types'
const props = defineProps<{ settings: Settings, busy: boolean }>()
const emit = defineEmits<{ save: [settings: Settings] }>()
const rows = ref((props.settings.currencies ?? []).map(c => ({ ...c, rate: rateText(c.rate) })))
const codes = computed(() => {
  const counts = new Map<string, number>()
  for (const { code } of rows.value) counts.set(code, (counts.get(code) ?? 0) + 1)
  return counts
})
function validCode(code: string) {
  return /^[A-Z]{3}$/.test(code) && code !== 'EUR' && codes.value.get(code) === 1
}
const valid = computed(() => rows.value.every(r => validCode(r.code) && r.name.trim() && parseRate(r.rate)))
function save() {
  if (valid.value) emit('save', { ...props.settings, currencies: rows.value.map(r => ({ ...r, rate: parseRate(r.rate)! })) })
}
</script>

<template>
  <form class="card currencies" @submit.prevent="save">
    <h3>Fremdwährung</h3>
    <p>Kurs in Euro je Einheit, bis zu vier Nachkommastellen. Beträge mit zwei Nachkommastellen.</p>
    <div v-for="(row, index) in rows" :key="index">
      <label>Code <input class="ui-field" v-model.trim="row.code" :aria-invalid="!validCode(row.code)" maxlength="3" placeholder="USD" @input="row.code = row.code.toUpperCase()"></label>
      <label>Name <input class="ui-field" v-model.trim="row.name" :aria-invalid="!row.name.trim()" maxlength="60"></label>
      <label>Kurs <input class="ui-field" v-model="row.rate" :aria-invalid="!parseRate(row.rate)" inputmode="decimal" placeholder="0,9200"></label>
      <label class="ui-choice"><input class="ui-check" v-model="row.active" type="checkbox"> Aktiv</label>
      <button type="button" class="ui-button ui-secondary ui-remove" @click="rows.splice(index, 1)">Entfernen</button>
    </div>
    <p v-if="!valid" role="alert">Name, eindeutigen dreistelligen Code und positiven Kurs prüfen.</p>
    <button class="ui-button ui-secondary" type="button" @click="rows.push({ code: '', name: '', rate: '', active: true })">+ Währung</button>
    <button class="ui-button ui-primary" :disabled="busy || !valid">Währungen speichern</button>
  </form>
</template>

<style scoped>
.currencies div { display: grid; grid-template-columns: 90px 1fr 1fr auto auto; align-items: end; gap: 12px; }
label:not(.ui-choice) { display: grid; gap: 4px; min-width: 0; }
[role=alert] { color: #b42318; }
</style>
