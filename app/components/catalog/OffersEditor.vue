<script setup lang="ts">
import { computed, ref } from 'vue'
import { BUTTON_ART_KEYS, BUTTON_COLORS, checkName, checkOfferLabel, checkPrice, cloneCatalog, splitPrice, validateCatalog, type Bundle, type Catalog } from '../../domain/catalog'
import { createRequestId, formatEuro } from '../../domain/register'
import { centsToEuroInput, parseEuroToCents } from '../register/euro'
import { COLOR_LABELS } from './palette'
import { ART_LABELS } from './productArt'

const props = defineProps<{ catalog: Catalog }>()
const emit = defineEmits<{ apply: [bundles: Bundle[]], close: [] }>()
const bundles = ref(cloneCatalog(props.catalog).bundles ?? [])
const current = ref<Bundle>()
const price = ref('')
const prices = ref<string[]>([])
const products = computed(() => props.catalog.products.filter(p => !p.archived && !p.openPrice && p.unitPriceCents > 0))
const productId = ref(products.value[0]?.productId)
const product = (id: string) => products.value.find(p => p.productId === id)
const issues = computed(() => validateCatalog({ ...props.catalog, bundles: bundles.value }).filter(i => i.key.startsWith('bundle:')))
const labelError = computed(() => current.value && checkOfferLabel(current.value.buttonLabel))
const minimumError = computed(() => {
  const b = current.value
  if (!b || b.items.length < 2 || b.priceCents >= b.items.length) return ''
  return `Für ${b.items.length} Komponenten sind mindestens ${formatEuro(b.items.length)} nötig (1 Cent je Komponente).`
})
function select(b: Bundle) {
  current.value = b
  price.value = centsToEuroInput(b.priceCents)
  prices.value = b.items.map(i => centsToEuroInput(i.priceCents))
}
function create() {
  bundles.value.push({
    id: createRequestId(), name: '', buttonLabel: '', categoryId: props.catalog.categories[0]!.id,
    buttonArt: 'auto', buttonColor: 'auto', visible: true, archived: false, priceCents: 0, items: [],
  })
  select(bundles.value.at(-1)!)
}
function split() {
  const b = current.value
  if (!b) return
  b.priceCents = parseEuroToCents(price.value) ?? 0
  if (minimumError.value) {
    prices.value = b.items.map(item => centsToEuroInput(item.priceCents))
    return
  }
  const cents = splitPrice(b.priceCents, b.items.map(i => product(i.productId)?.unitPriceCents ?? 0))
  prices.value = cents.map(centsToEuroInput)
  b.items.forEach((item, index) => {
    const p = product(item.productId)
    if (p) Object.assign(item, { name: p.name, vatRate: p.vatRate })
    item.priceCents = cents[index] ?? 0
  })
}
function add() {
  const p = product(productId.value ?? '')
  if (p && current.value) {
    current.value.items.push({ productId: p.productId, name: p.name, vatRate: p.vatRate, priceCents: 0 })
    split()
  }
}
</script>

<template>
  <div class="offers" role="dialog" aria-modal="true" aria-label="Aktionen" @keydown.esc.stop="emit('close')">
    <header>
      <h2>Aktionen</h2>
      <button class="ui-button ui-secondary" type="button" @click="emit('close')">Abbrechen</button>
      <button class="ui-button ui-primary" type="button" :disabled="!!issues.length" @click="emit('apply', bundles)">Übernehmen</button>
    </header>
    <p v-if="issues.length" id="offer-error" role="alert">{{ labelError || minimumError || issues[0]?.message }}</p>
    <div class="columns">
      <nav>
        <button class="ui-button ui-secondary" type="button" @click="create">+ Aktion</button>
        <button v-for="b in bundles" :key="b.id" class="ui-button ui-secondary ui-choice" type="button" :aria-pressed="b === current" @click="select(b)">
          {{ b.name || 'Neue Aktion' }} · {{ formatEuro(b.priceCents) }} {{ b.archived ? '(Archiv)' : '' }}
        </button>
      </nav>
      <section v-if="current">
        <div class="fields">
          <label>Name <input class="ui-field" v-model.trim="current.name" :aria-invalid="!!checkName(current.name, 'Aktion')"></label>
          <label>Taste <input class="ui-field" v-model.trim="current.buttonLabel" :aria-invalid="!!labelError"
            :aria-describedby="labelError ? 'offer-error' : undefined"></label>
          <label>Warengruppe
            <select class="ui-select" v-model="current.categoryId"><option v-for="c in catalog.categories" :key="c.id" :value="c.id">{{ c.label }}</option></select>
          </label>
          <label>Farbe
            <select class="ui-select" v-model="current.buttonColor"><option v-for="c in BUTTON_COLORS" :key="c" :value="c">{{ COLOR_LABELS[c] }}</option></select>
          </label>
          <label>Symbol
            <select class="ui-select" v-model="current.buttonArt"><option value="auto">Automatisch</option><option v-for="a in BUTTON_ART_KEYS" :key="a" :value="a">{{ ART_LABELS[a] }}</option></select>
          </label>
          <label>Aktionspreis in € <input class="ui-field" v-model="price" :aria-invalid="!!minimumError || !!checkPrice(current.priceCents, 1, 'Aktionspreis')"
            :aria-describedby="minimumError && !labelError ? 'offer-error' : undefined" inputmode="decimal" @input="split"></label>
        </div>
        <label class="flag"><input class="ui-check" v-model="current.visible" type="checkbox"> Sichtbar</label>
        <label class="flag"><input class="ui-check" v-model="current.archived" type="checkbox"> Archiviert</label>
        <div class="fields">
          <select class="ui-select" v-model="productId" aria-label="Komponente"><option v-for="p in products" :key="p.productId" :value="p.productId">{{ p.name }}</option></select>
          <button class="ui-button ui-secondary" type="button" @click="add">+ Komponente</button>
          <button class="ui-button ui-secondary" type="button"
            :disabled="current.items.length < 2 || !!minimumError || !!checkPrice(current.priceCents, 1, 'Aktionspreis')" @click="split">Preis aufteilen</button>
        </div>
        <div v-for="(item, i) in current.items" :key="i" class="fields">
          <span>{{ item.name }} · {{ item.vatRate }} %</span>
          <input class="ui-field" v-model="prices[i]" :aria-invalid="!!checkPrice(item.priceCents, 1, 'Komponentenpreis')" :aria-label="item.name + ' in Euro'" inputmode="decimal"
            @input="item.priceCents = parseEuroToCents(($event.target as HTMLInputElement).value) ?? 0">
          <button class="ui-button ui-secondary ui-remove" type="button" @click="current.items.splice(i, 1); split()">Entfernen</button>
        </div>
      </section>
      <p v-else>Aktion auswählen oder anlegen. Der Preis wird nach Listenpreisen aufgeteilt. Die Teilbeträge können angepasst werden.</p>
    </div>
  </div>
</template>

<style scoped>
.offers { position: fixed; inset: 12px; z-index: 120; box-shadow: 0 0 0 100vmax #12284087; background: white; padding: 18px; display: flex; flex-direction: column; border-radius: 16px; }
header { display: flex; align-items: center; gap: 12px; }
.offers header h2 { margin-right: auto; }
.columns { display: grid; grid-template-columns: 24% minmax(0, 1fr); gap: 20px; margin-top: 12px; min-height: 0; }
nav, section { overflow-y: auto; padding: 6px; }
nav button { width: 100%; margin-bottom: 6px; overflow-wrap: anywhere; white-space: normal; }
.fields { display: grid; grid-template-columns: repeat(3,minmax(0,1fr)); gap: 10px; align-items: center; margin-bottom: 10px; }
label { display: flex; gap: 6px; font-size: .9rem; font-weight: 750; }
.fields label { flex-direction: column; min-width: 0; }
.fields span { overflow-wrap: anywhere; }
.flag { display: inline-flex; align-items: center; min-height: 52px; margin: 0 18px 10px 0; }
.offers [role=alert] { margin: 10px 0 0; padding: 10px 14px; border-radius: 12px; background: #ffebeb; color: #942627; font-weight: 650; }
@media (max-width: 760px) {
  header { flex-wrap: wrap; }
  .columns { grid-template-columns: 1fr; overflow-y: auto; }
  nav, section { overflow: visible; }
  .fields { grid-template-columns: 1fr; }
}
</style>
