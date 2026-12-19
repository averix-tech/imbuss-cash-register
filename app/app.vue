<script setup lang="ts">
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { Checkout, SaleRequest, SaleResult } from './domain/register'
import RegisterScreen from './components/RegisterScreen.vue'

function recoverCheckout(): Promise<Checkout | null> {
  return invoke('recover_checkout')
}

async function saveSale(request: SaleRequest, previousId: string | null): Promise<SaleResult> {
  if (!isTauri()) {
    throw new Error('Zum Kassieren bitte die Desktop-App öffnen.')
  }
  return invoke<SaleResult>('save_demo_sale', { request, previousId })
}
</script>

<template>
  <RegisterScreen :save-sale="saveSale" :recover-checkout="isTauri() ? recoverCheckout : undefined" />
</template>
