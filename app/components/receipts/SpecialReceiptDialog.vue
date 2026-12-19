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
  printed: []
}>()

const HINTS: Partial<Record<FiscalReceiptKind, string>> = {
  start: 'Mit der BMF-Belegcheck-App prüfen. Prüfergebnis protokollieren und mit diesem Beleg aufbewahren.',
  annual: 'Mit der BMF-Belegcheck-App prüfen und mit dem Prüfergebnis aufbewahren.',
  monthly: 'Zwischenstand des Umsatzzählers zum Monatsende.',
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

function print(): void {
  printError.value = ''
  if (blocked.value) return
  try {
    window.print()
    emit('printed')
  } catch {
    printError.value = 'Drucken ist auf diesem Gerät gerade nicht möglich.'
  }
}

function close(): void {
  emit('close')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.stopPropagation()
  close()
}

onMounted(() => {
  window.addEventListener('keydown', onKeydown, true)
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown, true)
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
          <button type="button" class="receipt-icon-button" aria-label="Beleg schließen" @click="close">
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
          <button type="button" class="receipt-secondary" @click="close">Schließen</button>
          <button type="button" class="receipt-primary receipt-print-button" :disabled="blocked" @click="print">
            <Printer :size="19" aria-hidden="true" /> {{ label }} drucken
          </button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped src="./receipt.css"></style>
<style src="./receipt-print.css"></style>
