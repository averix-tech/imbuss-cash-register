<script setup lang="ts">
import { CircleCheck, KeyRound, TriangleAlert } from '@lucide/vue'
import { computed, onBeforeUnmount, ref } from 'vue'
import { cardPinInputError, isCardPin } from './fiscal'
import type { CardPinStatus } from './types'
import type { Fiscal } from './useFiscal'

/**
 * Eingabe der Karten-PIN. Die PIN lebt nur in diesem lokalen Feld, wird nach
 * jedem Versuch und beim Verlassen geleert und nie im Browser gespeichert.
 * Angezeigt wird ausschließlich der vom Backend gemeldete Einrichtungsstand.
 */
const props = defineProps<{ fiscal: Fiscal, cardPin: CardPinStatus | null | undefined }>()
const emit = defineEmits<{ /** Die PIN wurde vom Backend bestätigt. */ saved: [] }>()
const { busy, action } = props.fiscal

const pin = ref('')
/** Sperrt sofort, noch bevor der gemeinsame Busy-Zustand gesetzt ist. */
const sending = ref(false)

const inputError = computed(() => cardPinInputError(pin.value))
const ready = computed(() => isCardPin(pin.value))
const configured = computed(() => !!props.cardPin?.configured)
const sessionOnly = computed(() => !!props.cardPin?.sessionOnly)

async function save(): Promise<void> {
  if (sending.value || busy.value || !ready.value) return
  sending.value = true
  const value = pin.value
  pin.value = ''
  try {
    if (await props.fiscal.saveCardPin(value)) emit('saved')
  } finally {
    sending.value = false
  }
}

onBeforeUnmount(() => { pin.value = '' })
</script>

<template>
  <form class="card-pin" novalidate @submit.prevent="save">
    <div class="card-pin-row">
      <label class="field card-pin-field">Karten-PIN
        <input
          v-model="pin"
          class="card-pin-input"
          type="password"
          inputmode="numeric"
          autocomplete="off"
          spellcheck="false"
          autocapitalize="off"
          data-lpignore="true"
          data-1p-ignore
          :disabled="busy || sending"
          :aria-invalid="!!inputError"
          aria-describedby="card-pin-hint"
        >
      </label>
      <button type="submit" class="secondary-button save-card-pin" :disabled="busy || sending || !ready">
        <KeyRound :size="18" aria-hidden="true" /> {{ action === 'card-pin' ? 'PIN wird geprüft …' : 'PIN speichern und prüfen' }}
      </button>
    </div>
    <span v-if="inputError" id="card-pin-hint" class="field-error" role="alert">{{ inputError }}</span>
    <span v-else id="card-pin-hint" class="hint">4 oder 6 Ziffern · PIN der A-Trust a.sign RK CHIP</span>
    <p v-if="configured && sessionOnly" class="check check--warn card-pin-status card-pin-session" role="status">
      <TriangleAlert :size="18" aria-hidden="true" />
      <span><strong>PIN eingerichtet, nur für diese Sitzung.</strong>
        Kein sicherer Speicher des Betriebssystems verfügbar. Nach jedem Neustart der Kasse die PIN hier erneut eingeben.</span>
    </p>
    <p v-else-if="configured" class="check check--ok card-pin-status card-pin-ok" role="status">
      <CircleCheck :size="18" aria-hidden="true" /> PIN eingerichtet.
    </p>
    <p v-else class="check check--warn card-pin-status card-pin-missing" role="status">
      <TriangleAlert :size="18" aria-hidden="true" />
      <span>Keine PIN eingerichtet.</span>
    </p>
  </form>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped src="./fiscal.css"></style>
