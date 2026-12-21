<script setup lang="ts">
import { invoke } from '@tauri-apps/api/core'
import { ShieldAlert } from '@lucide/vue'
import { onMounted, ref } from 'vue'

import TouchInputHost from '../touch/TouchInputHost.vue'
import LegacyCheck from './LegacyCheck.vue'
import type { LegacyReview } from './types'

type Status = {
  mode: 'productive' | 'hold' | 'trial'
  hold: 'transfer' | 'controlLost' | null
  evidence: 'lastReceipt' | 'noFiscalHistory' | null
  fiscalReceipts: number
}

const emit = defineEmits<{ ready: [] }>()
const status = ref<Status>()
const review = ref<LegacyReview>()

function cancelReview() {
  review.value = undefined
  error.value = 'Die Dateien bleiben getrennt. Bei Unklarheiten die Kasse schließen und beide Dateien aus derselben Sicherung prüfen lassen.'
}
const busy = ref(false)
const error = ref('')
const qr = ref('')
const checked = ref(false)

async function check(action: 'continuity' | 'accept_restore' | 'approve_legacy' = 'continuity') {
  if (busy.value || (action === 'accept_restore' && !checked.value) || (action === 'approve_legacy' && !review.value)) return
  busy.value = true
  error.value = ''
  try {
    const evidence = status.value?.evidence === 'lastReceipt'
      ? { kind: 'lastReceipt', qrCode: qr.value.trim() } : { kind: 'noFiscalHistory' }
    const payload = action === 'approve_legacy' ? { review: review.value }
      : action === 'accept_restore' ? { evidence } : {}
    const result = await invoke<Status | { mode: 'legacy', review: LegacyReview }>(action, payload)
    review.value = undefined
    checked.value = false
    if (result.mode === 'productive') emit('ready')
    else if (result.mode === 'legacy') review.value = result.review
    else status.value = result
  } catch (reason) {
    review.value = undefined
    checked.value = false
    error.value = typeof reason === 'string' ? reason : 'Speicher und Schreibrechte prüfen. Bis zum erfolgreichen Abgleich nicht kassieren.'
  } finally {
    busy.value = false
  }
}
onMounted(() => check())
</script>

<template>
  <TouchInputHost />
  <main class="gate">
    <LegacyCheck v-if="review" :review="review" :busy="busy" @approve="check('approve_legacy')" @cancel="cancelReview" />
    <section v-else :aria-busy="busy">
      <ShieldAlert :size="32" />
      <h1>{{ status ? 'Kontinuität prüfen' : 'Kassenstand prüfen' }}</h1>
      <p v-if="error" role="alert">{{ error }}</p>
      <form v-if="status" @submit.prevent="check('accept_restore')">
        <strong>Verkauf gesperrt · {{ status.fiscalReceipts }} Fiskalbelege</strong>
        <p v-if="status.hold === 'controlLost'">Der lokale Kontrollstand fehlt oder ist unlesbar.</p>
        <p>Nur den neuesten Stand verwenden. Die bisherige Kasse darf nicht parallel weiterlaufen. Offene Zahlungen vor dem Fortsetzen mit Bargeld und Terminal abgleichen.</p>
        <label v-if="status.evidence === 'lastReceipt'">
          QR-Inhalt des letzten ausgegebenen Belegs (Nr. {{ status.fiscalReceipts }})
          <textarea v-model="qr" rows="3" autocomplete="off" spellcheck="false" :disabled="busy" required
            placeholder="Letzten Originalbeleg unabhängig von der Sicherung scannen oder QR-Inhalt einfügen" />
        </label>
        <label class="confirm"><input v-model="checked" type="checkbox" required :disabled="busy">
          Ich habe den letzten Stand unabhängig geprüft. Es gibt keine neueren Vorgänge und die alte Kasse ist außer Betrieb.
        </label>
        <button :disabled="busy || !checked || !status.evidence || (status.evidence === 'lastReceipt' && !qr.trim())">Nachweis prüfen und Kasse freigeben</button>
      </form>
      <button v-else-if="error" :disabled="busy" @click="check()">Erneut prüfen</button>
      <p v-else>Lokale Daten werden abgeglichen …</p>
    </section>
  </main>
</template>

<style scoped>
.gate { min-height: 100dvh; display: grid; place-items: center; background: #f3f6fa; color: #122840; font: 1rem/1.45 'DM Sans Variable', system-ui, sans-serif; }
section { margin: 16px; max-width: 600px; padding: 24px; background: white; border-radius: 18px; box-shadow: 0 8px 32px #12284014; }
svg, strong { color: #945201; }
h1 { margin: 4px 0 12px; font-size: 1.5rem; }
[role="alert"] { color: #942627; background: #ffebeb; padding: 12px; border-radius: 10px; }
textarea, button { width: 100%; font: inherit; box-sizing: border-box; padding: 12px; border-radius: 10px; }
textarea { border: 1px solid #8599ad; margin-top: 6px; }
.confirm { display: flex; gap: 12px; align-items: center; margin: 16px 0; cursor: pointer; }
input { flex: 0 0 26px; height: 26px; }
button { min-height: 52px; border: 0; background: #175cd3; color: white; font-weight: 750; cursor: pointer; }
button:disabled { background: #dce5ef; color: #465e78; }
</style>
