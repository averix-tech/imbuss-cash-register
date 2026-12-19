<script setup lang="ts">
import { Coffee, Sandwich, Utensils } from '@lucide/vue'
import ProductArt from './ProductArt.vue'
import { computed } from 'vue'
import type { Product, ProductCategory } from '../../domain/catalog'
import { formatEuro } from '../../domain/register'

const categoryIcons = { speisen: Utensils, getraenke: Coffee, snacks: Sandwich }

const props = defineProps<{
  products: readonly Product[]
  categories: readonly ProductCategory[]
  disabled?: boolean
}>()

const emit = defineEmits<{
  select: [product: Product]
}>()

const groupedCategories = computed(() =>
  props.categories
    .map(category => ({
      ...category,
      products: props.products.filter(product => product.categoryId === category.id),
    }))
    .filter(category => category.products.length > 0),
)
</script>

<template>
  <div class="product-grid">
    <section
      v-for="category in groupedCategories"
      :key="category.id"
      class="category-group"
      :class="`category--${category.id}`"
      :aria-labelledby="`category-${category.id}`"
    >
      <h2 :id="`category-${category.id}`">
        <component :is="categoryIcons[category.id]" :size="21" />
        {{ category.label }}
      </h2>
      <div class="product-buttons">
        <button
          v-for="product in category.products"
          :key="product.productId"
          type="button"
          class="product-button"
          :disabled="disabled"
          :aria-label="`${product.name} hinzufügen, ${formatEuro(product.unitPriceCents)}`"
          @click="emit('select', product)"
        >
          <span class="product-name">{{ product.name }}</span>
          <span class="product-price">{{ formatEuro(product.unitPriceCents) }}</span>
          <ProductArt class="art" :product-id="product.productId" />
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.product-grid {
  display: grid;
  grid-template-rows: 2fr 2fr 1.17fr;
  gap: clamp(12px, 2.3vh, 30px);
  min-height: 0;
  overflow-y: auto;
  margin: -5px;
  padding: 5px;
}
.category-group {
  --tile: #ffebd4;
  --border: #f4cba3;
  --accent: #93420d;
  display: flex;
  flex-direction: column;
  gap: clamp(7px, 1.2vh, 16px);
}
.category--getraenke { --tile: #dfedff; --border: #b9d5fa; --accent: #1756a4; }
.category--snacks { --tile: #dff4e8; --border: #afdcc7; --accent: #096846; }
h2 { display: flex; align-items: center; gap: 9px; }
h2 svg { color: var(--accent); }
.product-buttons {
  flex: 1;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  grid-auto-rows: minmax(76px, 1fr);
  gap: clamp(8px, 1.2vh, 14px);
}
button.product-button {
  position: relative;
  display: flex;
  flex-direction: column;
  justify-content: center;
  gap: clamp(5px, .75vh, 12px);
  padding: 7px clamp(10px, 1.1vw, 22px);
  text-align: left;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--tile);
  box-shadow: 0 2px 2px #1a345408;
}
.product-button:disabled { opacity: .7; }
.product-name {
  font-size: clamp(1.02rem, 1.36vw, 1.55rem);
  font-weight: 750;
  letter-spacing: -.025em;
  line-height: 1.12;
  max-width: 75%;
  overflow-wrap: anywhere;
}
.product-price {
  color: var(--accent);
  font-size: clamp(1rem, 1.25vw, 1.38rem);
  font-weight: 700;
}
.art {
  position: absolute;
  right: 4%;
  bottom: 10%;
  width: 27%;
  max-height: 75%;
  pointer-events: none;
  filter: drop-shadow(0 3px 1px #0f172a15);
}
@media (max-height: 700px) {
  .product-grid { gap: 10px; }
  .category-group { gap: 6px; }
  .product-buttons { grid-auto-rows: minmax(70px, 1fr); gap: 7px; }
  button.product-button { padding-block: 4px; gap: 3px; }
}
</style>
