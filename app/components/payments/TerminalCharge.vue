<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import type { TerminalApi } from './desktop'
import { isZvt, providerLabels, type TerminalState } from './types'

const props = defineProps<{ api: TerminalApi, initial: TerminalState, requestId: string, recovered: boolean }>()
const emit = defineEmits<{ approved: [], release: [] }>()
const state = ref(props.initial)
const local = isZvt(props.initial.provider)
const busy = ref(false)
const warning = ref('')
const evidence = ref('')
const result = ref('')
const reviewing = ref(false)
const canReconcile = computed(() => state.value.status === 'unknown' && !state.value.reference)
const waiting = computed(() => ['pending', 'unknown'].includes(state.value.status))
let timer: ReturnType<typeof setTimeout>
let closed = false
let polls = 0

const labels: Record<TerminalState['status'], string> = {
  new: 'Noch nicht gestartet',
  pending: 'Bitte Karte am Terminal vorlegen.',
  succeeded: 'Terminalzahlung bestätigt',
  declined: 'Kartenzahlung abgelehnt',
  cancelled: 'Kartenzahlung abgebrochen',
  unknown: 'Status unklar. Keine weitere Zahlung anfordern.',
  manual: 'Zahlungsart prüfen.',
  refunded: 'Bereits erstattet',
  refunding: 'Erstattung läuft',
  refundFailed: 'Erstattung fehlgeschlagen',
}

function accept(next: TerminalState) {
  if (closed) return
  if (next.provider !== props.initial.provider) throw new Error()
  state.value = next
  reviewing.value = false
  if (next.status === 'succeeded') emit('approved')
  if (!local && (next.status === 'pending' || (next.status === 'unknown' && next.reference)) && polls < 45) {
    timer = setTimeout(() => { polls++; void run('poll') }, next.status === 'unknown' ? 5000 : 2000)
  }
}

async function run(action: 'start' | 'poll' | 'cancel' | 'status' | 'reconcile') {
  if (busy.value || closed) return
  clearTimeout(timer)
  busy.value = true
  warning.value = ''
  try {
    accept(action === 'reconcile'
      ? await props.api.reconcile(props.requestId, evidence.value, result.value === 'paid')
      : await props.api.charge(props.requestId, action))
  } catch (problem) {
    warning.value = (typeof problem === 'string' ? problem + ' ' : '') + 'Status prüfen. Keine Zahlung erneut anfordern.'
  } finally {
    busy.value = false
  }
}

onMounted(() => {
  if (state.value.status === 'new' && !props.recovered) void run('start')
  else accept(state.value)
})
onUnmounted(() => { closed = true; clearTimeout(timer) })
</script>

<template>
  <div class="terminal">
    <strong>{{ providerLabels[state.provider] }}</strong>
    <div role="status" aria-live="polite" :class="{ 'ui-warning': warning || state.status === 'unknown' }">
      <template v-if="busy && state.status === 'new'">Terminalanzeige beachten. Auf Aufforderung Karte vorlegen.</template>
      <template v-else>{{ warning || labels[state.status] }}</template>
      <p v-if="state.message && !warning && !(state.status === 'unknown' && state.message === 'Status unbekannt')">{{ state.message }}</p>
      <p v-if="state.reference">Referenz · {{ state.reference }}</p>
    </div>
    <button class="ui-button ui-secondary" v-if="warning" :disabled="busy" @click="run('status')">Gespeicherten Status prüfen</button>
    <template v-else-if="reviewing">
      <p>Transaktion und Betrag beim Anbieter prüfen. Nur bei eindeutigem Ergebnis abschließen.</p>
      <label>Prüfnachweis (6–100 Zeichen, keine Kartendaten)
        <input class="ui-field" v-model.trim="evidence" :disabled="busy" maxlength="100">
      </label>
      <label><input class="ui-check" v-model="result" type="radio" value="paid" :disabled="busy"> Erfolgreiche Belastung geprüft</label>
      <label><input class="ui-check" v-model="result" type="radio" value="unpaid" :disabled="busy"> Keine Belastung geprüft</label>
      <button class="ui-button ui-primary" :disabled="busy || !result || evidence.length < 6" @click="run('reconcile')">Geprüftes Ergebnis übernehmen</button>
      <button class="ui-button ui-secondary" :disabled="busy" @click="reviewing = false">Zurück</button>
    </template>
    <template v-else>
      <button class="ui-button ui-primary" v-if="state.status === 'new'" :disabled="busy" @click="run('start')">Kartenzahlung starten</button>
      <button class="ui-button ui-secondary" v-if="['new', 'declined', 'cancelled'].includes(state.status)" :disabled="busy" @click="emit('release')">Zurück zur Bestellung</button>
      <template v-if="waiting && !local">
        <button class="ui-button ui-primary" :disabled="busy" @click="run('poll')">Status prüfen</button>
        <button class="ui-button ui-secondary" :disabled="busy" @click="run('cancel')">Zahlung abbrechen</button>
      </template>
      <button class="ui-button ui-secondary" v-if="canReconcile" :disabled="busy" @click="reviewing = true">Mit Anbieter abgleichen</button>
    </template>
  </div>
</template>

<style scoped>
.terminal { --control-height: 48px; display: grid; gap: 8px; overflow-wrap: anywhere; }
label:has([type=radio]) { display: flex; align-items: center; gap: 8px; min-height: 48px; }
</style>
