<script setup lang="ts">
import { Printer, ReceiptText, TriangleAlert, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { formatEuro } from '../../domain/register'
import FiscalBlock from './FiscalBlock.vue'
import { checkFiscalReceipt, FISCAL_KIND_LABELS, SPECIAL_KINDS } from './fiscalCode'
import { fiscalQrMatrix } from './fiscalQr'
import { receiptText, type FiscalReceipt, type FiscalReceiptKind, type ReceiptBusiness } from './receipt'

/**
 * Vorschau und Druck von Sonderbelegen (Start-, Null-, Monats-, Jahres-,
 * Sammel- und Trainingsbeleg). Gedruckt wird nur ein vollständig geprüfter Beleg.
 */
const props = defineProps<{
  fiscal: FiscalReceipt
  business: ReceiptBusiness
}>()

const emit = defineEmits<{
  close: []
}>()

const HINTS: Partial<Record<FiscalReceiptKind, string>> = {
  start: 'Mit der BMF-Belegcheck-App prüfen. Prüfergebnis protokollieren und mit diesem Beleg aufbewahren.',
  annual: 'Mit der BMF-Belegcheck-App prüfen und mit dem Prüfergebnis aufbewahren.',
  monthly: 'Zwischenstand des Umsatzzählers zum Monatsende.',
  closing: 'Außerbetriebnahme der Kasse. Diesen Schlussbeleg aufbewahren.',
  recovery: 'Signierter Sammelbeleg nach Wiederinbetriebnahme der Signaturerstellungseinheit.',
  zero: 'Nullbeleg ohne Umsatz.',
  training: 'Trainingsbuchung. Zählt nicht zum Umsatz.',
}

const dialog = ref<HTMLElement>()
const printError = ref('')

const check = computed(() => checkFiscalReceipt(props.fiscal, { kinds: SPECIAL_KINDS }))
const matrix = computed(() => check.value.ok ? fiscalQrMatrix(props.fiscal.qrPayload) : null)
const problems = computed(() => {
  if (!check.value.ok) return check.value.problems
  return matrix.value ? [] : ['QR-Code konnte nicht erzeugt werden.']
})
const blocked = computed(() => problems.value.length > 0)
const label = computed(() => FISCAL_KIND_LABELS[props.fiscal?.kind] ?? 'Sonderbeleg')
const totalCents = computed(() => check.value.ok ? check.value.code.amountsCents.reduce((sum, amount) => sum + amount, 0) : 0)
const businessName = computed(() => receiptText(props.business.name).trim())
const businessAddress = computed(() => receiptText(props.business.address).trim())

/**
 * Der Systemdruckdialog bestätigt keinen Ausdruck: Kassenpersonal prüft das Papier
 * selbst. Erneutes Drucken erzeugt keinen neuen Sonderbeleg, es druckt denselben.
 */
const printState = ref<'idle' | 'check' | 'failed' | 'done'>('idle')
const RETRY_HINT = 'Drucker prüfen (eingeschaltet, Papier, Verbindung), im Druckdialog den Bondrucker wählen '
  + 'und erneut drucken. Es entsteht kein neuer Beleg.'

function print(): void {
  printError.value = ''
  if (blocked.value) return
  if (typeof window.print !== 'function') {
    printState.value = 'failed'
    printError.value = 'Druckfunktion auf diesem Gerät nicht verfügbar. Der Beleg bleibt gespeichert. '
      + 'Drucker und Druckertreiber prüfen und unter Schicht → RKSV erneut drucken.'
    return
  }
  try {
    window.print()
    printState.value = 'check'
  } catch {
    printState.value = 'failed'
    printError.value = 'Drucken ist auf diesem Gerät gerade nicht möglich. Der Beleg bleibt gespeichert. ' + RETRY_HINT
  }
}

function answer(printed: boolean): void {
  if (printState.value !== 'check') return
  if (printed) {
    printState.value = 'done'
    return
  }
  printState.value = 'failed'
  printError.value = 'Kein vollständiger Ausdruck. Der Beleg bleibt gespeichert. ' + RETRY_HINT
}

function close(): void {
  if (printState.value === 'check') return
  emit('close')
}

const FOCUSABLE = 'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'

/** Hält den Tastaturfokus in der Vorschau, damit dahinter nichts ausgelöst wird. */
function trapTab(event: KeyboardEvent): void {
  const root = dialog.value
  if (!root) return
  const items = [...root.querySelectorAll<HTMLElement>(FOCUSABLE)]
  if (!items.length) {
    event.preventDefault()
    root.focus()
    return
  }
  const first = items[0]!
  const last = items[items.length - 1]!
  const active = document.activeElement as HTMLElement | null
  const inside = !!active && root.contains(active)
  if (event.shiftKey && (!inside || active === first || active === root)) {
    event.preventDefault()
    last.focus()
  } else if (!event.shiftKey && (!inside || active === last)) {
    event.preventDefault()
    first.focus()
  }
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key === 'Tab') {
    trapTab(event)
    return
  }
  if (event.key !== 'Escape') return
  event.stopPropagation()
  close()
}

/** Bei Fokus außerhalb (z. B. Mausklick daneben) zurück in die Vorschau holen. */
function onFocusIn(event: FocusEvent): void {
  const root = dialog.value
  if (root && event.target instanceof Node && !root.contains(event.target)) root.focus()
}

let returnFocus: HTMLElement | null = null

onMounted(() => {
  returnFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
  window.addEventListener('keydown', onKeydown, true)
  document.addEventListener('focusin', onFocusIn)
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown, true)
  document.removeEventListener('focusin', onFocusIn)
  // Erst nach dem Aufheben von „inert“ im Hintergrund kann der Fokus zurück.
  const target = returnFocus
  returnFocus = null
  void nextTick(() => {
    if (target?.isConnected && !target.closest('[inert]')) target.focus()
  })
})
</script>

<template>
  <Teleport to="body">
    <div class="receipt-print-host receipt-backdrop">
      <section
        ref="dialog"
        class="receipt-dialog"
        role="dialog"
        aria-modal="true"
        aria-labelledby="special-receipt-title"
        tabindex="-1"
      >
        <header class="receipt-dialog-head receipt-screen-only">
          <div class="receipt-head-title">
            <ReceiptText :size="22" aria-hidden="true" />
            <div>
              <p class="receipt-eyebrow">Sonderbeleg</p>
              <h2 id="special-receipt-title">{{ blocked ? label : `${label} Nr. ${receiptText(fiscal.receiptId)}` }}</h2>
            </div>
          </div>
          <button type="button" class="receipt-icon-button" aria-label="Beleg schließen" :disabled="printState === 'check'" @click="close">
            <X :size="22" />
          </button>
        </header>

        <div class="receipt-preview">
          <div v-if="blocked" class="receipt-blocked receipt-screen-only" role="alert">
            <TriangleAlert :size="22" aria-hidden="true" />
            <div>
              <strong>Beleg kann nicht gedruckt werden</strong>
              <p>Die gespeicherten Fiskaldaten sind unvollständig oder widersprüchlich. Ein Ausdruck wäre kein gültiger Beleg.</p>
              <ul><li v-for="problem in problems" :key="problem">{{ problem }}</li></ul>
              <p>Bitte RKSV-Status und Datenerfassungsprotokoll prüfen.</p>
            </div>
          </div>
          <article v-else class="receipt-paper special-paper" :data-kind="fiscal.kind" aria-label="Belegvorschau">
            <header class="receipt-block receipt-center">
              <p class="receipt-business">{{ businessName }}</p>
              <p v-if="businessAddress" class="receipt-small receipt-address">{{ businessAddress }}</p>
              <p class="receipt-kind special-kind">{{ label.toUpperCase() }}</p>
              <p v-if="fiscal.period" class="receipt-period">Abschlusszeitraum {{ fiscal.period }}</p>
              <p v-if="fiscal.replaces">Ersatz für Jahresbeleg Nr. {{ fiscal.replaces }}</p>
            </header>
            <FiscalBlock :fiscal="fiscal" :matrix="matrix!" part="meta" />
            <dl class="receipt-block receipt-sums">
              <div class="receipt-total"><dt>GESAMT</dt><dd class="special-total">{{ formatEuro(totalCents) }}</dd></div>
            </dl>
            <p v-if="HINTS[fiscal.kind]" class="receipt-small receipt-block special-hint">{{ HINTS[fiscal.kind] }}</p>
            <FiscalBlock :fiscal="fiscal" :matrix="matrix!" part="code" />
          </article>
        </div>

        <footer class="receipt-dialog-actions receipt-screen-only">
          <p v-if="printError" class="receipt-error" role="alert">{{ printError }}</p>
          <template v-if="printState === 'check'">
            <p class="receipt-print-check" role="status">
              Bitte Ausdruck prüfen: Liegt der {{ label }} vollständig und lesbar im Drucker?
              <small>Druckdialog abgebrochen, falscher Drucker oder kein Papier? Dann „Nicht gedruckt“ tippen.</small>
            </p>
            <button type="button" class="receipt-secondary receipt-not-printed" @click="answer(false)">Nicht gedruckt</button>
            <button type="button" class="receipt-primary receipt-printed-button" @click="answer(true)">Ausdruck vollständig</button>
          </template>
          <template v-else>
            <p v-if="printState === 'done'" class="receipt-print-done" role="status">Ausdruck bestätigt. Beleg aufbewahren.</p>
            <button type="button" class="receipt-secondary" @click="close">Schließen</button>
            <button type="button" class="receipt-primary receipt-print-button" :disabled="blocked" @click="print">
              <Printer :size="19" aria-hidden="true" />
              {{ printState === 'failed' ? 'Erneut drucken' : printState === 'done' ? 'Nochmals drucken' : `${label} drucken` }}
            </button>
          </template>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped src="./receipt.css"></style>
<style scoped>
.receipt-print-check {
  flex: 1 1 100%;
  margin: 0;
  padding: 9px 11px;
  border-radius: 10px;
  background: #fff1d6;
  color: #784309;
  font-weight: 650;
}
.receipt-print-check small {
  display: block;
  margin-top: 2px;
  font-weight: 500;
}
.receipt-print-done {
  flex: 1 1 100%;
  margin: 0;
  color: #17603a;
  font-weight: 700;
}
</style>
<style src="./receipt-print.css"></style>
