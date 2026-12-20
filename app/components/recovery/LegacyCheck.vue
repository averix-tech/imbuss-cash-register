<script setup lang="ts">
import { ref } from 'vue'
import { Database, FileCheck2, LockKeyhole, ReceiptText } from '@lucide/vue'
import { formatEuro } from '../../domain/register'
import type { LegacyReview } from './types'

defineProps<{ review: LegacyReview, busy: boolean }>()
const emit = defineEmits<{ approve: [], cancel: [] }>()
const checked = ref(false)

function localTime(value: string) {
  const date = new Date(value)
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString('de-AT', {
    dateStyle: 'medium', timeStyle: 'short', timeZone: 'Europe/Vienna',
  })
}
</script>

<template>
  <form class="review" aria-labelledby="legacy-title" :aria-busy="busy" @submit.prevent="checked && !busy && emit('approve')">
    <header>
      <span class="lock"><LockKeyhole :size="22" /></span>
      <div>
        <strong>Übernahme angehalten</strong>
        <h1 id="legacy-title">Gehören beide Dateien zur selben Kasse?</h1>
      </div>
    </header>
    <p>Die offene Zahlung ist keiner Parkbestellung zugeordnet. Vergleichen Sie beide Dateien mit Ihren Aufzeichnungen und dem letzten Beleg.</p>
    <div class="comparison">
      <section>
        <h2><ReceiptText :size="20" /> Zahlungsjournal</h2>
        <div class="amount">Offene Zahlung <b>{{ formatEuro(review.totalCents) }}</b></div>
        <div v-for="line in review.request.lines" :key="line.lineId">
          {{ line.quantity }} × {{ line.name }}
          <span v-for="extra in line.extras" :key="extra.id"> · {{ extra.name }}</span>
        </div>
        <div v-for="pay in review.request.payments" :key="pay.method">
          {{ pay.method === 'card' ? 'Karte' : 'Bar' }} · {{ formatEuro(pay.amountCents) }}
          <span v-if="pay.tenderedCents > pay.amountCents"> · gegeben {{ formatEuro(pay.tenderedCents) }}</span>
        </div>
        <small>Buchungs-ID · {{ review.request.requestId }}</small>
      </section>
      <section>
        <h2><Database :size="20" /> Verkaufsdatei</h2>
        <template v-if="review.lastSale">
          <div class="amount">Letzter Beleg Nr. {{ review.lastSale.saleId }} <b>{{ formatEuro(review.lastSale.totalCents) }}</b></div>
          <div>{{ localTime(review.lastSale.createdAt) }} Uhr</div>
        </template>
        <b v-else>Noch keine Belege gespeichert</b>
        <div>Belege insgesamt · {{ review.saleCount }} &nbsp; Geparkt · {{ review.parkedOrders }}</div>
        <small v-if="review.lastSale">Buchungs-ID · {{ review.lastSale.requestId }}</small>
      </section>
    </div>
    <p class="notice">
      <strong>{{ review.cardPayment ? 'Letzte Transaktion am Terminal prüfen. Karte nicht erneut belasten.' : 'Bargeld abgleichen. Nicht erneut kassieren.' }}</strong>
      Die Freigabe verbindet die Dateien dauerhaft. Der Verkauf bleibt bis zum nächsten Schritt offen.
    </p>
    <label>
      <input v-model="checked" type="checkbox" required :disabled="busy">
      Ich habe die Angaben unabhängig geprüft. Beide Dateien gehören zur selben Kasse und zum selben Datenstand.
    </label>
    <footer>
      <button type="button" :disabled="busy" @click="emit('cancel')">Gesperrt lassen</button>
      <button class="approve" :disabled="busy || !checked"><FileCheck2 :size="20" /> {{ busy ? 'Wird geprüft …' : 'Dateien verbinden' }}</button>
    </footer>
  </form>
</template>

<style scoped>
.review { width: min(840px, 100% - 32px); box-sizing: border-box; padding: 24px 28px; margin: 16px 0; background: white; border-radius: 20px; box-shadow: 0 8px 32px #12284014; }
header, h2, label, footer, button, .amount { display: flex; align-items: center; gap: 10px; }
header { gap: 16px; }
.lock { display: grid; place-items: center; flex: none; width: 52px; height: 52px; background: #fff1d6; border-radius: 16px; }
header strong, .lock { color: #854300; }
h1 { margin: 0; font-size: 1.48rem; line-height: 1.25; }
p { margin: 14px 0; }
.comparison { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 14px; }
section { padding: 16px 18px; background: #f5f8fc; border: 1px solid #dce5ef; border-radius: 14px; overflow-wrap: anywhere; }
h2 { font-size: 1rem; color: #1757b7; margin: 0 0 10px; }
.amount, footer { justify-content: space-between; }
.amount { margin-bottom: 4px; font-weight: 650; }
.amount b { font-size: 1.2rem; }
small { display: block; color: #506782; margin-top: 6px; }
.notice { padding: 12px 16px; color: #763c00; border-radius: 12px; background: #fff4de; }
.notice strong { display: block; }
label { gap: 14px; min-height: 50px; cursor: pointer; }
input { flex: 0 0 26px; height: 26px; margin: 0; accent-color: #175cd3; }
footer { margin-top: 18px; }
button { min-height: 52px; padding: 0 22px; background: white; border: 1px solid #c0cede; color: #122840; border-radius: 12px; font: inherit; font-weight: 700; cursor: pointer; }
.approve { background: #175cd3; border-color: transparent; color: white; }
button:disabled { background: #dce5ef; color: #465e78; cursor: default; }
button:enabled:hover { filter: brightness(.94); }
@media (max-width: 700px) {
  .comparison { grid-template-columns: 1fr; }
  footer { flex-wrap: wrap; }
}
</style>
