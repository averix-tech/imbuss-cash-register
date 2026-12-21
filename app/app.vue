<script setup lang="ts">
import { ref } from 'vue'
import ContinuityGate from './components/recovery/ContinuityGate.vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { createRequestId, type Checkout, type SaleRequest, type SaleResult } from './domain/register'
import { terminal } from './components/payments/desktop'
import { devices } from './components/devices/desktop'
import { operations } from './components/operations/desktop'
import RegisterScreen from './components/RegisterScreen.vue'
import type { RegisterStorage } from './components/register/types'

const storage: RegisterStorage | undefined = isTauri() ? {
  operations,
  terminal,
  devices,
  getReceipt: saleId => invoke('get_receipt', { saleId }),
  searchSales: (query, beforeId) => invoke('search_sales', { query: { ...query, beforeId } }),
  maintainBackup: () => invoke('maintain_backup'),
  getCatalog: () => invoke('get_catalog'),
  saveCatalog: catalog => invoke('save_catalog', { requestId: createRequestId(), catalog }),
  park: order => invoke('park_order', { order }),
  listParked: () => invoke('list_parked_orders'),
  reserve: (request, previousId, cardMode) => invoke('reserve_payment', { request, previousId, cardMode }),
  confirmCard: requestId => invoke('confirm_card', { requestId }),
  release: requestId => invoke('release_payment', { requestId }),
  discard: id => invoke('discard_parked_order', { id }),
  listSales: beforeId => invoke('list_sales', { beforeId }),
  confirmRefund: reversalSaleId => invoke('confirm_card_refund', { reversalSaleId }),
  reverse: (requestId, payload) => invoke('reverse_sale', { requestId, ...payload }),
} : undefined

const ready = ref(!storage)

function recoverCheckout(): Promise<Checkout | null> {
  return invoke('recover_checkout')
}

async function saveSale(request: SaleRequest, previousId: string | null): Promise<SaleResult> {
  if (!storage) throw new Error('Zum Kassieren bitte die Desktop-App öffnen.')
  return invoke('save_demo_sale', { request, previousId })
}
</script>

<template>
  <ContinuityGate v-if="!ready" @ready="ready = true" />
  <RegisterScreen v-else @restored="ready = false" :storage="storage" :save-sale="saveSale" :recover-checkout="storage ? recoverCheckout : undefined" />
</template>
