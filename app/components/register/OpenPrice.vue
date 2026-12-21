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
const valid = computed(() => hasVisibleContent(name.value) && utf8ByteLength(name.value) <= MAX_NAME_BYTES
  && cents.value > 0 && cents.value <= MAX_PRICE_CENTS)
function apply() {
  if (valid.value) emit('confirm', { ...props.product, name: name.value.trim(), unitPriceCents: cents.value })
}
</script>

<template>
  <div class="price-layer" @keydown.esc="emit('close')">
    <form role="dialog" aria-modal="true" aria-label="Freier Artikel" @submit.prevent="apply">
      <h2>{{ product.name }} · {{ product.vatRate }} % USt</h2>
      <label>Text <input v-model="name" required></label>
      <label>Preis in Euro <input ref="input" v-model="price" inputmode="decimal" data-inline-pad></label>
      <NumPad @press="input && writeKey(input, $event)" />
      <button type="button" @click="emit('close')">Abbrechen</button>
      <button type="submit" :disabled="!valid">Übernehmen</button>
    </form>
  </div>
</template>

<style scoped>
.price-layer { position: fixed; z-index: 60; inset: 0; display: grid; place-items: center; background: #12284088; }
form { display: grid; grid-template-columns: 1fr 1fr; background: white; padding: 20px; gap: 12px; max-width: 520px; border-radius: 16px; }
h2, .num-pad { grid-column: span 2; }
input, button { width: 100%; min-height: 52px; padding: 8px; font: inherit; border: 1px solid #b5c6db; border-radius: 10px; }
button[type=submit] { background: #175cd3; color: white; }
</style>
