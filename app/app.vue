<script setup lang="ts">
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { Checkout, SaleRequest, SaleResult } from './domain/register'
import RegisterScreen from './components/RegisterScreen.vue'
import type { RegisterStorage } from './components/register/types'

const storage: RegisterStorage | undefined = isTauri() ? {
  park: order => invoke('park_order', { order }),
  listParked: () => invoke('list_parked_orders'),
  listSales: () => invoke('list_sales'),
  reverse: (requestId, payload) => invoke('reverse_sale', { requestId, ...payload }),
} : undefined

function recoverCheckout(): Promise<Checkout | null> {
  return invoke('recover_checkout')
}

async function saveSale(request: SaleRequest, previousId: string | null): Promise<SaleResult> {
  if (!storage) throw new Error('Zum Kassieren bitte die Desktop-App öffnen.')
  return invoke('save_demo_sale', { request, previousId })
}
</script>

<template>
  <RegisterScreen :storage="storage" :save-sale="saveSale" :recover-checkout="storage ? recoverCheckout : undefined" />
</template>
