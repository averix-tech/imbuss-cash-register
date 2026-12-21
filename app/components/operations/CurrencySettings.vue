<script setup lang="ts">
import { computed, ref } from 'vue'
import { parseRate, rateText } from '../../domain/currency'
import type { Settings } from './types'
const props = defineProps<{ settings: Settings, busy: boolean }>()
const emit = defineEmits<{ save: [settings: Settings] }>()
const rows = ref((props.settings.currencies ?? []).map(c => ({ ...c, rate: rateText(c.rate) })))
const valid = computed(() => new Set(rows.value.map(r => r.code)).size === rows.value.length
  && rows.value.every(r => /^[A-Z]{3}$/.test(r.code) && r.code !== 'EUR' && r.name.trim() && parseRate(r.rate)))
function save() {
  if (valid.value) emit('save', { ...props.settings, currencies: rows.value.map(r => ({ ...r, rate: parseRate(r.rate)! })) })
}
</script>

<template>
  <form class="card currencies" @submit.prevent="save">
    <h3>Fremdwährung</h3>
    <p>Kurs in Euro je Einheit, bis zu vier Nachkommastellen. Beträge mit zwei Nachkommastellen.</p>
    <div v-for="(row, index) in rows" :key="index">
      <label>Code <input v-model.trim="row.code" maxlength="3" placeholder="USD" @input="row.code = row.code.toUpperCase()"></label>
      <label>Name <input v-model.trim="row.name" maxlength="60"></label>
      <label>Kurs <input v-model="row.rate" inputmode="decimal" placeholder="0,9200"></label>
      <label><input v-model="row.active" type="checkbox"> Aktiv</label>
      <button type="button" class="secondary-button" @click="rows.splice(index, 1)">Entfernen</button>
    </div>
    <p v-if="!valid" role="alert">Name, eindeutigen dreistelligen Code und positiven Kurs prüfen.</p>
    <button class="secondary-button" type="button" @click="rows.push({ code: '', name: '', rate: '', active: true })">+ Währung</button>
    <button class="primary-button" :disabled="busy || !valid">Währungen speichern</button>
  </form>
</template>

<style scoped>
.currencies div { display: grid; grid-template-columns: 90px 1fr 1fr auto auto; align-items: end; gap: 12px; }
input { font: inherit; border: 1px solid #cfdbea; border-radius: 9px; display: block; min-height: 52px; width: 100%; padding: 8px; }
input[type=checkbox] { width: 24px; display: inline-block; vertical-align: middle; }
</style>
