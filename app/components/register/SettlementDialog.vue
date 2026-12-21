<script setup lang="ts">
import { foreignText } from '../../domain/currency'
import TerminalCharge from '../payments/TerminalCharge.vue'
import type { TerminalApi } from '../payments/desktop'
import type { TerminalState } from '../payments/types'
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { Banknote, CreditCard, ShieldCheck } from '@lucide/vue'
import { calculateOrderSummary, formatEuro, type SaleRequest } from '../../domain/register'

const props = defineProps<{
  terminal?: TerminalState
  api?: TerminalApi
  request: SaleRequest
  cardConfirmed: boolean
  recovered: boolean
  busy: boolean
}>()
const emit = defineEmits<{ approved: [], card: [], release: [], settle: [] }>()
const summary = computed(() => calculateOrderSummary(props.request))
const cash = computed(() => props.request.payments.find(p => p.method === 'cash'))
const card = computed(() => props.request.payments.find(p => p.method === 'card'))
const resolving = ref(false)
const cleared = ref(false)
const dialog = ref<HTMLElement>()
function escape(event: KeyboardEvent) {
  if (event.key === 'Escape' && !props.busy && !props.terminal) {
    resolving.value = !resolving.value
    cleared.value = false
  }
}
onMounted(() => {
  dialog.value?.focus()
  window.addEventListener('keydown', escape)
})
onUnmounted(() => window.removeEventListener('keydown', escape))
</script>

<template>
  <div class="shade">
    <section ref="dialog" class="settlement" role="dialog" aria-modal="true" aria-labelledby="settlement-title" tabindex="-1">
      <header>
        <span><ShieldCheck :size="19" /> Vorgang lokal gesichert</span>
        <h2 id="settlement-title">{{ resolving ? 'Zahlung aufheben?' : recovered ? 'Zahlung abgleichen' : 'Zahlung abschließen' }}</h2>
      </header>
      <div class="body">
        <div class="amount"><strong>Gesamt</strong><strong>{{ formatEuro(summary.totalCents) }}</strong></div>
        <p class="items">{{ request.lines.map(line => line.quantity + ' × ' + line.name).join(' · ') }}</p>
        <p v-if="recovered" class="warning">Unterbrochener Vorgang. Prüfen Sie vor dem Abschluss, was bereits bezahlt wurde. Keine Zahlung doppelt anfordern.</p>
        <p v-if="recovered && card && !terminal" class="warning recovered-card">
          {{ cardConfirmed
            ? 'Kartenzahlung wurde bereits bestätigt. Karte nicht erneut belasten.'
            : 'Am Terminal die letzte Transaktion prüfen. Nur bei Erfolg bestätigen, sonst „Zahlung klären“.' }}
        </p>
        <section v-if="card">
          <div class="amount"><span><CreditCard :size="20" /> Karte am Terminal</span><strong>{{ formatEuro(card.amountCents) }}</strong></div>
          <TerminalCharge v-if="terminal && api" :api="api" :initial="terminal" :request-id="request.requestId"
            :recovered="recovered" @approved="emit('approved')" @release="emit('release')" />
          <p v-else-if="cardConfirmed" class="done">Terminalzahlung bestätigt</p>
          <label v-else-if="!resolving">
            <input id="payment-card-confirmed" type="checkbox" :checked="false" :disabled="busy" @change="emit('card')">
            Zahlung am externen Terminal erfolgreich
          </label>
        </section>
        <section v-if="cash">
          <p v-if="terminal && !cardConfirmed" class="warning">Bargeld erst nach bestätigter Kartenzahlung annehmen.</p>
          <div class="amount"><span><Banknote :size="20" /> Baranteil</span><strong>{{ formatEuro(cash.amountCents) }}</strong></div>
          <div v-if="cash.tipCents" class="amount"><span>Bartrinkgeld</span>{{ formatEuro(cash.tipCents) }}</div>
          <p v-if="cash.foreign">{{ foreignText(cash.foreign) }}</p>
          <div class="amount"><span>Bargeld</span>{{ formatEuro(cash.tenderedCents) }}</div>
          <div class="amount done"><span>Rückgeld</span>{{ formatEuro(cash.tenderedCents - cash.amountCents - (cash.tipCents ?? 0)) }}</div>
        </section>
        <template v-if="resolving">
          <p class="warning">Prüfen Sie alle Beträge. Geben Sie erhaltenes Bargeld zurück. Bereits bezahlte Kartenbeträge müssen Sie zuerst am externen Terminal rückerstatten.</p>
          <label><input v-model="cleared" type="checkbox" :disabled="busy"> Keine Zahlung erhalten oder vollständig zurückerstattet</label>
        </template>
      </div>
      <footer v-if="resolving">
        <button :disabled="busy" @click="resolving = false; cleared = false">Zurück</button>
        <button class="release" :disabled="busy || !cleared" @click="emit('release')">Vorgang aufheben</button>
      </footer>
      <footer v-else-if="!terminal || cardConfirmed">
        <button v-if="!terminal" class="resolve" :disabled="busy" @click="resolving = true">Zahlung klären</button>
        <button class="settle" :disabled="busy || (!!card && !cardConfirmed)" @click="emit('settle')">
          {{ busy ? 'Speichern …' : cash ? 'Bargeld erhalten & buchen' : 'Verkauf buchen' }}
        </button>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.shade { position: fixed; inset: 0; z-index: 51; display: grid; place-items: center; padding: 14px; background: #12284087; }
.settlement { width: min(540px,100%); background: white; border-radius: 20px; box-shadow: 0 16px 70px #12284044; overflow: hidden; max-height: calc(100dvh - 28px); display: flex; flex-direction: column; outline: none; }
header { background: var(--ink); color: white; padding: 18px 24px; }
header span { color: #b6e9da; font-size: .9rem; margin-bottom: 5px; }
.body { padding: 18px 24px; overflow: auto; }
.amount, span, label, footer { display: flex; align-items: center; gap: 10px; }
.amount { justify-content: space-between; font-weight: 650; }
.body > .amount { font-size: 1.65rem; }
p.items { margin: 4px 0 0; color: var(--muted); font-size: .95rem; }
.body section { display: grid; gap: 8px; background: #f2f6fc; padding: 14px; margin-top: 12px; border-radius: 12px; }
label { min-height: 46px; cursor: pointer; color: #164eb2; font-weight: 650; }
input { width: 24px; height: 24px; flex-shrink: 0; }
p.warning { background: #fff1d6; padding: 10px 12px; border-radius: 10px; color: #784309; margin: 10px 0; }
.done { color: #056b4b; font-weight: 750; }
footer { justify-content: space-between; border-top: 1px solid var(--line); padding: 14px 24px; }
footer button { min-height: 52px; border-radius: 12px; border: 1px solid #cfdbea; padding: 0 16px; background: white; font-weight: 700; }
button.settle, button.release { background: var(--primary); color: white; border: none; }
button.release { background: #b42124; }
button:disabled { opacity: .5; }
</style>
