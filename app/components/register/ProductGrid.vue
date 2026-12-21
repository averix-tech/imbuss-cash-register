<script setup lang="ts">
import { Coffee, CookingPot, LayoutGrid, Sandwich, Utensils } from '@lucide/vue'
import ProductArt from './ProductArt.vue'
import { computed } from 'vue'
import { buttonLabelOf, isSellable, type Product, type ProductCategory } from '../../domain/catalog'
import { formatEuro } from '../../domain/register'
import { categoryTone, resolveTone, toneStyle } from '../catalog/palette'

/** Produkte dürfen optional Tastenangaben aus dem Katalog mitbringen. */
type GridProduct = Product & {
  buttonLabel?: string
  buttonColor?: Parameters<typeof resolveTone>[0]
  buttonArt?: string
  visible?: boolean
  archived?: boolean
}

const knownIcons = { speisen: Utensils, getraenke: Coffee, snacks: Sandwich } as const

function categoryIcon(category: ProductCategory) {
  const known = knownIcons[category.id as keyof typeof knownIcons]
  if (known) return known
  const label = category.label.toLocaleLowerCase('de-AT')
  if (/getr[aä]nk|drink|kaffee|bier|wein|saft/.test(label)) return Coffee
  if (/snack|s[uü][sß]|dessert|beilage|geb[aä]ck/.test(label)) return Sandwich
  if (/speise|essen|men[uü]|grill|kebab|d[oö]ner|warm/.test(label)) return Utensils
  if (/suppe|eintopf|topf/.test(label)) return CookingPot
  return LayoutGrid
}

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
    .map((category, index) => {
      const tone = categoryTone(index)
      const products = (props.products as readonly GridProduct[])
        .filter(product => product.categoryId === category.id && isSellable(product))
        .map(product => ({
          product,
          label: buttonLabelOf(product),
          style: toneStyle(resolveTone(product.buttonColor, index)),
        }))
      return { ...category, domId: `category-${index}`, icon: categoryIcon(category), style: toneStyle(tone), products }
    })
    .filter(category => category.products.length > 0),
)

/** Zeilenanteile wie im bewährten Layout (2 : 2 : 1,17), größere Sortimente scrollen. */
const gridRows = computed(() =>
  groupedCategories.value
    .map(category => `minmax(min-content, ${Math.max(Math.ceil(category.products.length / 3), 1.17)}fr)`)
    .join(' '),
)
</script>

<template>
  <div v-if="groupedCategories.length === 0" class="product-grid product-grid--empty" role="status">
    <LayoutGrid :size="40" aria-hidden="true" />
    <p class="empty-title">Keine Artikel in der Kasse</p>
    <p class="empty-hint">Legen Sie unter „Sortiment“ Artikel an oder blenden Sie die Tasten ein.</p>
  </div>
  <div v-else class="product-grid" :style="{ gridTemplateRows: gridRows }">
    <section
      v-for="category in groupedCategories"
      :key="category.id"
      class="category-group"
      :style="category.style"
      :aria-labelledby="category.domId"
    >
      <h2 :id="category.domId">
        <component :is="category.icon" :size="21" aria-hidden="true" />
        <span class="category-label" :title="category.label">{{ category.label }}</span>
      </h2>
      <div class="product-buttons">
        <button
          v-for="entry in category.products"
          :key="entry.product.productId"
          type="button"
          class="product-button"
          :style="entry.style"
          :disabled="disabled"
          :aria-label="`${entry.label} hinzufügen, ${entry.product.openPrice ? 'Freier Preis' : formatEuro(entry.product.unitPriceCents)}`"
          @click="emit('select', entry.product)"
        >
          <span class="product-name">{{ entry.label }}</span>
          <span class="product-price">{{ entry.product.openPrice ? 'Freier Preis' : formatEuro(entry.product.unitPriceCents) }}</span>
          <ProductArt class="art" :product-id="entry.product.productId" :name="entry.product.name" :art="entry.product.buttonArt" />
        </button>
      </div>
    </section>
  </div>
</template>

<style scoped>
.product-grid {
  display: grid;
  /* Die Spalte nie breiter als der verfügbare Platz, auch bei langen Gruppennamen. */
  grid-template-columns: minmax(0, 1fr);
  min-width: 0;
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
  min-width: 0;
}
h2 { display: flex; align-items: center; gap: 9px; min-width: 0; }
h2 svg { flex: none; color: var(--accent); }
.category-label { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.product-buttons {
  flex: 1;
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  grid-auto-rows: minmax(76px, 1fr);
  gap: clamp(8px, 1.2vh, 14px);
}
button.product-button {
  position: relative;
  min-width: 0;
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
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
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
.product-grid--empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  height: 100%;
  min-height: 240px;
  margin: 0;
  border: 2px dashed #cfdbea;
  border-radius: 16px;
  color: var(--muted, #53687f);
  text-align: center;
}
.product-grid--empty p { margin: 0; }
.empty-title { color: var(--ink, #122840); font-size: 1.25rem; font-weight: 750; }
.empty-hint { max-width: 34ch; }
@media (max-height: 700px) {
  .product-grid { gap: 10px; }
  .category-group { gap: 6px; }
  .product-buttons { grid-auto-rows: minmax(70px, 1fr); gap: 7px; }
  button.product-button { padding-block: 4px; gap: 3px; }
}
</style>
