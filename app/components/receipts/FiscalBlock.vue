<script setup lang="ts">
import { computed } from 'vue'
import FiscalQrCode from './FiscalQrCode.vue'
import { FISCAL_KIND_LABELS } from './fiscalCode'
import type { QrMatrix } from './fiscalQr'
import { formatReceiptTime, receiptText, type FiscalReceipt } from './receipt'

/**
 * Fiskalischer Teil eines Belegs: Belegart, Belegnummer, Kassen-ID, Zeitpunkt,
 * gegebenenfalls der Ausfallhinweis und der QR-Code. Wird nur mit geprüften
 * Daten und fertiger QR-Matrix eingebunden.
 */
const props = defineProps<{ fiscal: FiscalReceipt, matrix: QrMatrix, part: 'meta' | 'code' }>()

const label = computed(() => FISCAL_KIND_LABELS[props.fiscal.kind])
</script>

<template>
  <template v-if="part === 'meta'">
    <p v-if="fiscal.signatureFailed" class="fiscal-outage" role="note">SICHERHEITSEINRICHTUNG AUSGEFALLEN</p>
    <p v-if="fiscal.kind === 'training'" class="receipt-flag fiscal-training">TRAININGSBUCHUNG – KEIN UMSATZ</p>
    <dl class="receipt-block receipt-meta fiscal-meta">
      <div><dt>Belegart</dt><dd class="fiscal-kind">{{ label }}</dd></div>
      <div><dt>Beleg-Nr.</dt><dd class="fiscal-receipt-id">{{ receiptText(fiscal.receiptId) }}</dd></div>
      <div><dt>Kassen-ID</dt><dd class="fiscal-register-id">{{ receiptText(fiscal.registerId) }}</dd></div>
      <div><dt>Zeitpunkt</dt><dd class="fiscal-issued-at">{{ formatReceiptTime(fiscal.issuedAt) }}</dd></div>
    </dl>
  </template>
  <figure v-else class="receipt-block fiscal-code">
    <FiscalQrCode :matrix="matrix" :label="`QR-Code ${label} ${fiscal.receiptId}`" />
    <figcaption v-if="fiscal.signatureFailed" class="fiscal-outage fiscal-outage--code">Sicherheitseinrichtung ausgefallen</figcaption>
  </figure>
</template>

<style scoped src="./receipt.css"></style>
