<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue'
import { centsToEuroInput } from '../register/euro'
import { formatEuro } from '../../domain/register'
import { useStaff } from '../staff/staff'
import { formatIsoDate, isIsoDate } from './operations'
import { interval, presets, reportRows, type Preset } from './reports'
import type { PrintRow } from '../receipts/receipt'
import type { Operations } from './useOperations'
import type { Shift } from './types'

const props = defineProps<{ ops: Operations, today: string, blocked: boolean, printReport?: (rows: PrintRow[]) => Promise<boolean> }>()
const emit = defineEmits<{ pendingRange: [pending: boolean] }>()
const { report, reportDate, reportLoading, busy } = props.ops
const staff = useStaff()
const preset = ref<Preset>('Tag')
const end = ref(reportDate.value)
const employee = ref('')
const printing = ref(false)
const locked = computed(() => busy.value || reportLoading.value || printing.value)
const message = ref('')
const paper = ref('')
const anchor = ref(reportDate.value)
const startInvalid = computed(() => !isIsoDate(anchor.value) || anchor.value > props.today)
const endInvalid = computed(() => !isIsoDate(end.value) || (!startInvalid.value && anchor.value > end.value))
const invalidRange = computed(() => startInvalid.value || endInvalid.value)
const pendingRange = computed(() => preset.value === 'Zeitraum' && (invalidRange.value
  || !report.value || anchor.value !== report.value.date || end.value !== (report.value.endDate ?? report.value.date)))
watch(pendingRange, pending => emit('pendingRange', pending))
const distinct = computed(() => new Set(report.value?.operators?.map(o => o.employeeId)).size)
watch(reportDate, date => {
  if (preset.value === 'Tag') anchor.value = date
})
watch(report, current => {
  if (current?.detail && !current.employeeName) {
    anchor.value = current.date
    employee.value = ''
    preset.value = 'Tag'
  }
})
function load(next: Preset) {
  if (locked.value || (next === 'Zeitraum' && invalidRange.value)) return
  // Ein ungültiger Entwurf darf die festen Zeiträume nicht blockieren.
  if (startInvalid.value) anchor.value = reportDate.value
  const range = interval(anchor.value, next, end.value)
  preset.value = next
  message.value = ''
  void props.ops.loadReport(range.from, { ...range, detail: next === 'Tag', employeeId: employee.value || undefined })
}
async function print(part: 'report' | 'groups' | Shift) {
  if (!report.value || props.blocked || pendingRange.value || locked.value) return
  printing.value = true
  message.value = ''
  try {
    const rows = reportRows(report.value, part)
    if (await props.printReport?.(rows)) {
      message.value = 'Druckauftrag gesendet. Ausdruck prüfen.'
      return
    }
    paper.value = rows.map(r => r.type === 'text' ? r.text : r.type === 'rule' ? '-'.repeat(48)
      : r.type === 'pair' ? r.left.padEnd(48 - r.right.length) + r.right : '').join('\n')
    await nextTick()
    window.print()
  } catch (problem) {
    message.value = problem instanceof Error ? problem.message : 'Bericht konnte nicht gedruckt werden.'
  } finally {
    printing.value = false
    paper.value = ''
  }
}
</script>

<template>
  <div class="report-tools">
    <button class="ui-button ui-secondary ui-choice" v-for="name in presets" :key="name" :disabled="locked" :aria-pressed="name === preset"
      @click="name === 'Zeitraum' ? preset = name : load(name)">{{ name }}</button>
    <div v-if="preset === 'Zeitraum'" class="report-range">
      <label class="field">Von <input class="ui-field" v-model="anchor" type="date" :max="today" :aria-invalid="startInvalid"
        :aria-describedby="startInvalid ? 'report-start-error' : undefined"></label>
      <label class="field">Bis <input class="ui-field" v-model="end" type="date"
        :aria-invalid="endInvalid" :aria-describedby="endInvalid ? 'report-end-error' : undefined"></label>
      <button class="ui-button ui-primary" :disabled="locked || invalidRange" @click="load(preset)">Anzeigen</button>
    </div>
    <label v-if="staff?.people.value.length" class="field">Bediener
      <select class="ui-select" v-model="employee" :disabled="locked || (preset === 'Zeitraum' && invalidRange)" @change="load(preset)">
        <option value="">Alle Bediener</option>
        <option v-for="person in staff.people.value" :key="person.id" :value="person.id">{{ person.name }}</option>
      </select>
    </label>
    <p v-if="preset === 'Zeitraum' && startInvalid" id="report-start-error" class="field-error" role="alert">Bitte ein Startdatum bis heute wählen.</p>
    <p v-else-if="preset === 'Zeitraum' && endInvalid" id="report-end-error" class="field-error" role="alert">Bitte das Enddatum prüfen.</p>
    <div v-if="report" class="report-print">
      <strong v-if="preset === 'Zeitraum'" class="loaded-range" role="status">
        Geladener Bericht · {{ formatIsoDate(report.date) }} – {{ formatIsoDate(report.endDate ?? report.date) }}
        <template v-if="pendingRange"> · Für Druck und CSV zuerst Zeitraum anzeigen.</template>
      </strong>
      <button class="ui-button ui-secondary" :disabled="locked || blocked || pendingRange" @click="print('report')">Kassenbericht drucken</button>
      <button class="ui-button ui-secondary" :disabled="locked || blocked || pendingRange" @click="print('groups')">Gruppenprüfung drucken</button>
      <button class="ui-button ui-secondary" v-for="shift in report.shifts.filter(s => s.closedAt)" :key="shift.shiftId" :disabled="locked || blocked || pendingRange"
        @click="print(shift)">Schichtabschluss SCH-{{ shift.shiftId }} drucken</button>
    </div>
    <p v-if="message" role="status">{{ message }}</p>
  </div>
  <h3 v-if="report?.employeeName">Auswertung für {{ report.employeeName }}</h3>
  <section v-if="report?.operators?.length" class="card">
    <h4>Bediener ({{ distinct }})</h4>
    <table class="data-table">
      <thead><tr><th>Name</th><th>Verkäufe</th><th>Umsatz</th><th>Stornos</th><th>Stornobetrag</th></tr></thead>
      <tbody><tr v-for="p in report.operators" :key="p.employeeId + p.name">
        <td>{{ p.name }}</td><td>{{ p.sales }}</td><td>{{ formatEuro(p.revenue) }}</td><td>{{ p.reversals }}</td><td>{{ formatEuro(p.reversalCents) }}</td>
      </tr></tbody>
    </table>
  </section>
  <section v-if="report && Object.keys(report.foreign ?? {}).length" class="card">
    <h4>Fremdwährung</h4>
    <p v-for="(h, code) in report.foreign" :key="code">{{ centsToEuroInput(h.units) }} {{ code }} · {{ formatEuro(h.euroCents) }}</p>
  </section>
  <div v-if="report" class="report-grid">
    <section v-for="(rows, title) in { Warengruppen: report.groups, Artikel: report.articles, Aktionen: report.bundles, 'Freie Artikel': report.openPrices }" :key="title" class="card">
      <h4>{{ title }}</h4>
      <table class="data-table">
        <thead><tr><th>Name</th><th>Menge</th><th>Brutto</th></tr></thead>
        <tbody><tr v-for="item in rows" :key="item.id + item.name">
          <td>{{ item.name }}</td><td>{{ item.quantity }}</td><td>{{ formatEuro(item.grossCents) }}</td>
        </tr></tbody>
      </table>
    </section>
  </div>
  <Teleport to="body"><pre v-if="paper" class="report-paper">{{ paper }}</pre></Teleport>
</template>

<style scoped src="./operations.css"></style>
<style scoped>
.report-tools, .report-range, .report-print { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 8px; }
.report-print, .loaded-range, .report-tools > .field-error { flex-basis: 100%; }
.report-tools select { max-width: 240px; }
.report-range { flex: 1 0 min(100%, 500px); }
.data-table :is(th, td):not(:first-child) { text-align: right; white-space: nowrap; }
td { overflow-wrap: anywhere; white-space: normal; }
</style>
<style>
.report-paper { display: none; }
@media print {
  body:has(.report-paper) > :not(.report-paper) { display: none !important; }
  .report-paper { display: block; font: 8pt/1.3 monospace; width: 72mm; white-space: pre-wrap; overflow-wrap: anywhere; }
}
</style>
