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
    <div role="status" aria-live="polite">
      <template v-if="busy && state.status === 'new'">Terminalanzeige beachten. Auf Aufforderung Karte vorlegen.</template>
      <template v-else>{{ warning || labels[state.status] }}</template>
      <p v-if="state.message && !warning">{{ state.message }}</p>
      <p v-if="state.reference">Referenz · {{ state.reference }}</p>
    </div>
    <button v-if="warning" :disabled="busy" @click="run('status')">Gespeicherten Status prüfen</button>
    <template v-else-if="reviewing">
      <p>Transaktion und Betrag beim Anbieter prüfen. Nur bei eindeutigem Ergebnis abschließen.</p>
      <label>Prüfnachweis (6–100 Zeichen, keine Kartendaten)
        <input v-model.trim="evidence" :disabled="busy" maxlength="100">
      </label>
      <label><input v-model="result" type="radio" value="paid" :disabled="busy"> Erfolgreiche Belastung geprüft</label>
      <label><input v-model="result" type="radio" value="unpaid" :disabled="busy"> Keine Belastung geprüft</label>
      <button :disabled="busy || !result || evidence.length < 6" @click="run('reconcile')">Geprüftes Ergebnis übernehmen</button>
      <button :disabled="busy" @click="reviewing = false">Zurück</button>
    </template>
    <template v-else>
      <button v-if="state.status === 'new'" :disabled="busy" @click="run('start')">Kartenzahlung starten</button>
      <button v-if="['new', 'declined', 'cancelled'].includes(state.status)" :disabled="busy" @click="emit('release')">Zurück zur Bestellung</button>
      <template v-if="waiting && !local">
        <button :disabled="busy" @click="run('poll')">Status prüfen</button>
        <button :disabled="busy" @click="run('cancel')">Zahlung abbrechen</button>
      </template>
      <button v-if="canReconcile" :disabled="busy" @click="reviewing = true">Mit Anbieter abgleichen</button>
    </template>
  </div>
</template>

<style scoped>
.terminal { display: grid; gap: 8px; overflow-wrap: anywhere; }
button, input { min-height: 48px; border-radius: 10px; padding: 6px 12px; border: 1px solid #cfdbea; background: white; font: inherit; color: inherit; }
button { font-weight: 700; color: #164eb2; }
input:not([type=radio]) { width: 100%; user-select: text; }
label:has([type=radio]) { display: flex; align-items: center; gap: 8px; }
input[type=radio] { width: 24px; }
button:disabled { opacity: .5; }
</style>
