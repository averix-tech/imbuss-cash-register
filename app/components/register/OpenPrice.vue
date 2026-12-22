<script setup lang="ts">
import { ref, computed } from 'vue'
import { MAX_NAME_BYTES, MAX_PRICE_CENTS, utf8ByteLength, type Product } from '../../domain/catalog'
import { hasVisibleContent } from '../../domain/visibleText'
import NumPad from '../touch/NumPad.vue'
import { writeKey } from '../touch/input'
import { parseEuroToCents } from './euro'

const props = defineProps<{ product: Product }>()
const emit = defineEmits<{ confirm: [value: Product], close: [] }>()
const name = ref('')
const price = ref('')
const input = ref<HTMLInputElement>()
const cents = computed(() => parseEuroToCents(price.value) ?? 0)
const validName = computed(() => hasVisibleContent(name.value) && utf8ByteLength(name.value) <= MAX_NAME_BYTES)
const validPrice = computed(() => cents.value > 0 && cents.value <= MAX_PRICE_CENTS)
const valid = computed(() => validName.value && validPrice.value)
function apply() {
  if (valid.value) emit('confirm', { ...props.product, name: name.value.trim(), unitPriceCents: cents.value })
}
</script>

<template>
  <div class="price-layer" @keydown.esc="emit('close')">
    <form role="dialog" aria-modal="true" aria-label="Freier Artikel" @submit.prevent="apply">
      <h2>{{ product.name }} · {{ product.vatRate }} % USt</h2>
      <label>Text <input class="ui-field" v-model="name" :aria-invalid="!!name && !validName" required></label>
      <label>Preis in Euro <input class="ui-field" ref="input" v-model="price" :aria-invalid="!!price && !validPrice" inputmode="decimal" data-inline-pad></label>
      <NumPad @press="input && writeKey(input, $event)" />
      <button class="ui-button ui-secondary" type="button" @click="emit('close')">Abbrechen</button>
      <button class="ui-button ui-primary" type="submit" :disabled="!valid">Übernehmen</button>
    </form>
  </div>
</template>

<style scoped>
.price-layer { position: fixed; z-index: 60; inset: 0; display: grid; place-items: center; background: #12284088; }
form { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); background: white; padding: 20px; gap: 12px; width: min(520px, 100% - 24px); max-height: calc(100dvh - 24px); overflow-y: auto; border-radius: 16px; }
h2, .num-pad { grid-column: span 2; }
label { display: flex; flex-direction: column; gap: 6px; font-size: .9rem; font-weight: 750; }
h2 { overflow-wrap: anywhere; }
</style>
