<script setup lang="ts">
import { Printer, RefreshCw, ShieldAlert, ShieldCheck, ShieldQuestion, Wrench } from '@lucide/vue'
import { computed, onMounted, ref, watch } from 'vue'
import FiscalOperation from './FiscalOperation.vue'
import FiscalOutage from './FiscalOutage.vue'
import FiscalSetup from './FiscalSetup.vue'
import { formatViennaDateTime, RECEIPT_LABELS } from './fiscal'
import type { FiscalReceipt, FiscalStorage } from './types'
import { useFiscal } from './useFiscal'

const props = defineProps<{
  storage: FiscalStorage
  /** Nur für Tests: erzeugt Vorgangs-IDs. */
  generateId?: () => string
}>()

const emit = defineEmits<{
  /** Der RKSV-Zustand im Backend hat sich geändert. */
  changed: []
  /** Ein vom Backend erzeugter Beleg soll gedruckt werden. */
  print: [receipt: FiscalReceipt]
  /** true, solange ein Vorgang läuft (zum Sperren des umgebenden Dialogs). */
  busy: [busy: boolean]
}>()

const fiscal = useFiscal(
  props.storage,
  { changed: () => emit('changed'), print: receipt => emit('print', receipt) },
  props.generateId,
)
const { status, stale, loadError, busy, error, notice, printed, production } = fiscal

const badge = computed(() => {
  if (!status.value || stale.value) return { kind: 'unknown', text: busy.value ? 'Status wird geprüft …' : 'Status unbekannt' }
  if (status.value.outage) return { kind: 'outage', text: 'Signaturausfall' }
  if (production.value) return { kind: 'production', text: 'Produktivbetrieb' }
  return { kind: 'setup', text: 'Inbetriebnahme offen' }
})

const BADGE_ICONS = { unknown: ShieldQuestion, outage: ShieldAlert, production: ShieldCheck, setup: Wrench } as const

const searchNumber = ref('')
async function findSpecial() {
  if (!props.storage.findSpecial || busy.value) return
  busy.value = true
  error.value = notice.value = ''
  try {
    emit('print', await props.storage.findSpecial(searchNumber.value.trim()))
  } catch (reason) {
    error.value = typeof reason === 'string' ? reason : 'Sonderbeleg konnte nicht geöffnet werden.'
  } finally {
    busy.value = false
  }
}

function print(receipt: FiscalReceipt): void {
  if (busy.value) return
  emit('print', receipt)
}

onMounted(() => { void fiscal.init() })

watch(busy, value => emit('busy', value))
</script>

<template>
  <div class="panel fiscal-panel" :aria-busy="busy">
    <header class="fiscal-head">
      <div>
        <p class="eyebrow">Registrierkassensicherheitsverordnung</p>
        <h3 class="fiscal-title">RKSV</h3>
      </div>
      <p class="fiscal-badge" :class="`fiscal-badge--${badge.kind}`" aria-live="polite">
        <component :is="BADGE_ICONS[badge.kind as keyof typeof BADGE_ICONS]" :size="18" aria-hidden="true" /> {{ badge.text }}
      </p>
      <button type="button" class="icon-button reload-status" :disabled="busy" aria-label="Status neu laden" @click="fiscal.init">
        <RefreshCw :size="20" />
      </button>
    </header>

    <p v-if="error" class="banner banner--error inline fiscal-error" role="alert">{{ error }}</p>
    <p v-if="notice" class="banner banner--info inline fiscal-notice" role="status">{{ notice }}</p>

    <div v-if="loadError" class="card load-error">
      <p class="banner banner--error inline" role="alert">{{ loadError }}</p>
      <p class="muted">Ohne bestätigten Status zeigt die Kasse keinen Produktivbetrieb an. Eingaben bleiben erhalten.</p>
      <button type="button" class="secondary-button retry-status" :disabled="busy" @click="fiscal.init">Erneut prüfen</button>
    </div>
    <p v-else-if="!status" class="muted">RKSV-Status wird geladen …</p>

    <template v-if="status && !stale">
      <FiscalOutage v-if="status.outage" :fiscal="fiscal" :outage="status.outage" />

      <div v-if="printed" class="check check--ok printed">
        <Printer :size="18" aria-hidden="true" />
        <div>
          <strong>{{ RECEIPT_LABELS[printed.kind] }} {{ printed.receiptNumber }}</strong>
          <p>{{ formatViennaDateTime(printed.createdAt) }}{{ printed.signatureFailed ? ' · Sicherheitseinrichtung ausgefallen' : '' }}</p>
        </div>
        <button type="button" class="chip reprint" :disabled="busy" @click="print(printed)">Erneut drucken</button>
      </div>

      <form v-if="production && storage.findSpecial" class="field-row" @submit.prevent="findSpecial">
        <label class="field grow">Sonderbeleg erneut öffnen
          <input v-model="searchNumber" inputmode="numeric" pattern="[1-9][0-9]*" required placeholder="Fiskalische Belegnummer" :disabled="busy">
        </label>
        <button type="submit" class="secondary-button" :disabled="busy || !searchNumber.trim()">Öffnen</button>
        <button v-if="status.startReceipt" type="button" class="secondary-button" :disabled="busy" @click="print(status.startReceipt)">Startbeleg</button>
      </form>
      <button v-if="production && status.annualVerificationPending" class="secondary-button" :disabled="busy" @click="print(status.annualVerificationPending)">Jahresbeleg öffnen</button>
      <FiscalOperation v-if="production" :fiscal="fiscal" :status="status" />
      <FiscalSetup v-else :fiscal="fiscal" :status="status" :can-reveal="!!storage.revealAesKey" @print="print" />
    </template>
  </div>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped src="./fiscal.css"></style>
