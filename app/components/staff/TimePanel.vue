<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { createRequestId } from '../../domain/register'
import { formatViennaDateTime, viennaDate } from '../operations/operations'
import type { OperationsStorage } from '../operations/types'
import { useStaff } from './staff'
import { labels, localTimes, hours, summary, timeCsv, type Entry } from './time'

const props = defineProps<{ storage: OperationsStorage }>()
const staff = useStaff()!
const emit = defineEmits<{ busy: [busy: boolean], changed: [] }>()
const employee = ref('')
const from = ref(viennaDate().slice(0, 8) + '01')
const to = ref(viennaDate())
const now = ref(Date.now())
const timer = setInterval(() => { now.value = Date.now() }, 30000)
onUnmounted(() => clearInterval(timer))
const rows = ref<Entry[]>()
const report = computed(() => rows.value && summary(rows.value, from.value, to.value, now.value))
const endInvalid = computed(() => !to.value || (!!from.value && (from.value > to.value || report.value === null)))
const selected = ref<Entry>()
const day = ref('')
const time = ref('')
const note = ref('')
const choice = ref(0)
const options = computed(() => localTimes(day.value, time.value))
const busy = ref(false)
const message = ref('')
const available = computed(() => staff.people.value.filter(p => staff.manager.value || p.id === staff.id.value))
watch(staff.id, id => { employee.value = id ?? '' }, { immediate: true })
let token = 0
async function load() {
  const current = ++token
  selected.value = rows.value = undefined
  message.value = ''
  if (!employee.value || !staff.api?.time) return
  try {
    const entries = await staff.api.time.entries(employee.value)
    if (current === token) rows.value = entries
  } catch {
    if (current === token) message.value = 'Zeitbuchungen konnten nicht geladen werden.'
  }
}
watch([employee, staff.id, staff.revision], load, { immediate: true })
function edit(entry: Entry) {
  selected.value = entry
  const instant = new Date(entry.at)
  day.value = viennaDate(instant)
  time.value = instant.toLocaleTimeString('de-AT', { timeZone: 'Europe/Vienna', hour: '2-digit', minute: '2-digit' })
  choice.value = Math.max(0, options.value.findIndex(d => Math.abs(+d - +instant) < 60000))
  note.value = ''
}
async function run(action: () => Promise<void>) {
  if (busy.value) return
  emit('busy', true)
  busy.value = true
  try {
    await action()
  } catch (problem) {
    message.value = typeof problem === 'string' ? problem : 'Vorgang fehlgeschlagen. Bitte neu laden.'
  } finally {
    busy.value = false
    emit('busy', false)
  }
}
function correct() {
  const entry = selected.value
  const at = options.value[choice.value]
  const recordedById = staff.id.value
  const api = staff.api?.time
  if (!entry || !at || !recordedById || !api || !note.value.trim()) return
  void run(async () => {
    await api.record({ requestId: createRequestId(), employeeId: employee.value, recordedById,
      at: at.toISOString(), replacesId: entry.id, kind: entry.kind, note: note.value })
    await staff.refresh()
    emit('changed')
  })
}
function download() {
  const data = report.value
  if (!data) return
  const name = available.value.find(p => p.id === employee.value)?.name ?? ''
  void run(async () => {
    message.value = await props.storage.exportCsv('arbeitszeit-' + data.from + '.csv', timeCsv(name, data)) ?? ''
  })
}
</script>

<template>
  <section class="card">
    <h3>Arbeitszeit</h3>
    <fieldset :disabled="busy">
      <label>Mitarbeiter <select class="ui-select" v-model="employee"><option v-for="p in available" :key="p.id" :value="p.id">{{ p.name }}</option></select></label>
      <label>Von <input class="ui-field" v-model="from" type="date" :aria-invalid="!from"
        :aria-describedby="!from ? 'time-range-error' : undefined"></label>
      <label>Bis <input class="ui-field" v-model="to" type="date" :aria-invalid="endInvalid"
        :aria-describedby="endInvalid ? 'time-range-error' : undefined"></label>
      <button class="ui-button ui-secondary" @click="load">Aktualisieren</button>
      <button class="ui-button ui-secondary" :disabled="!report" @click="download">CSV exportieren</button>
      <p v-if="!from || endInvalid" id="time-range-error" class="field-error" role="alert">Bitte den Zeitraum prüfen.</p>
    </fieldset>
    <p v-if="message" role="status">{{ message }}</p>
    <template v-if="report">
      <strong>Arbeitszeit {{ hours(report.work) }} · Pause {{ hours(report.pause) }} (Std.:Min.)</strong>
      <div v-for="entry in report.rows" :key="entry.id" class="entry">
        {{ formatViennaDateTime(entry.at) }} · {{ labels[entry.kind] }} {{ entry.note }}
        <button class="ui-button ui-secondary" v-if="staff.manager.value" :disabled="busy" @click="edit(entry)">Korrigieren</button>
        <form v-if="selected === entry" @submit.prevent="correct">
          <fieldset :disabled="busy">
            <label>Datum <input class="ui-field" v-model="day" type="date" @input="choice = 0"></label>
            <label>Wiener Zeit <input class="ui-field" v-model="time" type="time" @input="choice = 0"></label>
            <label v-if="options.length === 2">Zeitumstellung
              <select class="ui-select" v-model="choice">
                <option :value="0">Sommerzeit</option><option :value="1">Winterzeit</option>
              </select>
            </label>
            <label>Grund <input class="ui-field" v-model="note" required maxlength="500"></label>
            <button class="ui-button ui-primary" type="submit" :disabled="!note.trim() || !options[choice]">Korrektur speichern</button>
          </fieldset>
        </form>
      </div>
    </template>
  </section>
</template>

<style scoped>
.field-error { flex-basis: 100%; }
fieldset { display: flex; flex-wrap: wrap; border: 0; gap: 8px; align-items: end; padding: 12px 0; }
label { display: grid; gap: 4px; }
button, label, select { max-width: 220px; }
.entry { padding: 8px 0; border-top: 1px solid #cfdbea; overflow-wrap: anywhere; }
</style>
