<script setup lang="ts">
import { invoke, isTauri } from '@tauri-apps/api/core'
import type { SaleRequest, SaleResult } from './domain/register'
import RegisterScreen from './components/RegisterScreen.vue'

async function saveSale(request: SaleRequest): Promise<SaleResult> {
  if (!isTauri()) {
    throw new Error('Zum Kassieren bitte die Desktop-App öffnen.')
  }
  return invoke<SaleResult>('save_demo_sale', { request })
}
</script>

<template>
  <RegisterScreen :save-sale="saveSale" />
</template>
