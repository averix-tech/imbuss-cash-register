<script setup lang="ts">
import {
  Archive, ArchiveRestore, ArrowDown, ArrowUp, Check, Eye, EyeOff, FolderPlus, ImagePlus, Plus, Trash2, TriangleAlert, X,
} from '@lucide/vue'
import OffersEditor from './OffersEditor.vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  BUTTON_COLORS,
  buttonLabelOf,
  checkPrice,
  cloneCatalog,
  createUniqueId,
  formatVatRate,
  issueKey,
  MAX_EXTRAS_PER_PRODUCT,
  MAX_CATEGORIES,
  MAX_PRODUCTS,
  moveItem,
  moveProductWithinCategory,
  normalizeCatalog,
  validateCatalog,
  VAT_RATES,
  type ButtonArt,
  type ButtonColor,
  type Catalog,
  type CatalogIssue,
  type CatalogProduct,
  type VatRate,
} from '../../domain/catalog'
import { formatEuro } from '../../domain/register'
import { centsToEuroInput, parseEuroToCents } from '../register/euro'
import ProductArt from '../register/ProductArt.vue'
import { categoryTone, COLOR_LABELS, resolveTone, toneStyle } from './palette'
import { ART_LABELS, resolveArtKey } from './productArt'
import SymbolGallery from './SymbolGallery.vue'

const ARCHIVE = '__archiv__'

const props = defineProps<{
  catalog: Catalog
  busy?: boolean
  error?: string
  /** Artikel, die in der offenen Bestellung stehen und deren Konditionen erst nach Parken oder Kassieren geändert werden dürfen. */
  blockedProductIds?: readonly string[]
}>()

/**
 * Nach einer destruktiven Aktion rückt ein anderer Artikel, ein anderes Extra
 * oder eine andere Warengruppe an dieselbe Stelle. Ein zweiter, versetzter Tipp
 * darf dort nichts löschen oder archivieren.
 */
const DESTRUCTIVE_LOCK_MS = 700

/**
 * Nach Öffnen und Schließen der Symbolgalerie liegt ein anderes Bedienelement
 * unter dem Finger. Wie in der Kasse (450 ms Tippsperre nach Dialogwechseln)
 * fängt eine unsichtbare Fläche den zweiten Kontakt eines Doppeltipps ab.
 */
const GALLERY_GUARD_MS = 450

const emit = defineEmits<{
  save: [catalog: Catalog]
  cancel: []
}>()

const dialog = ref<HTMLElement>()
const nameInput = ref<HTMLInputElement>()
const categoryInput = ref<HTMLInputElement>()

const draft = ref<Catalog>(cloneCatalog(props.catalog))
const baseline = ref(contentOf(draft.value))
/** Rohtexte der Preisfelder, Schlüssel = Fehlerschlüssel des Feldes. */
const priceTexts = ref<Record<string, string>>({})
const touched = ref(new Set<string>())
const submitted = ref(false)
const newProductIds = ref(new Set<string>())
const confirmDiscard = ref(false)
/** Artikel, dessen Symbolgalerie gerade offen ist. */
const galleryProductId = ref<string | null>(null)
const notice = ref<{ text: string, undoProductId?: string } | null>(null)

const destructiveLocked = ref(false)
let destructiveTimer: ReturnType<typeof setTimeout> | undefined

const galleryGuard = ref(false)
let galleryGuardTimer: ReturnType<typeof setTimeout> | undefined

function guardGalleryTransition(): void {
  galleryGuard.value = true
  clearTimeout(galleryGuardTimer)
  galleryGuardTimer = setTimeout(() => { galleryGuard.value = false }, GALLERY_GUARD_MS)
}

/** Tastaturbedienung: Enter/Leertaste lösen während der Tippsperre keine Schaltfläche aus. */
function galleryKeyGuard(event: KeyboardEvent): void {
  if ((event.key !== 'Enter' && event.key !== ' ') || !galleryGuard.value) return
  event.preventDefault()
  event.stopPropagation()
}

/** Führt eine destruktive Aktion nur aus, wenn kein Folgetipp-Schutz aktiv ist. */
function guarded(action: () => void): void {
  if (destructiveLocked.value || props.busy) return
  action()
  destructiveLocked.value = true
  clearTimeout(destructiveTimer)
  destructiveTimer = setTimeout(() => { destructiveLocked.value = false }, DESTRUCTIVE_LOCK_MS)
}

const blockedIds = computed(() => new Set(props.blockedProductIds ?? []))
/** Verkaufskonditionen des gewählten Artikels sind wegen der offenen Bestellung gesperrt. */
const offers = ref(false)
const conditionsLocked = computed(() => !!selectedProductId.value && blockedIds.value.has(selectedProductId.value))

const selectedCategoryId = ref<string>(draft.value.categories[0]?.id ?? ARCHIVE)
const selectedProductId = ref<string | null>(null)

function contentOf(catalog: Catalog): string {
  return JSON.stringify({ categories: catalog.categories, products: catalog.products, bundles: catalog.bundles ?? [] })
}

function reset(): void {
  draft.value = cloneCatalog(props.catalog)
  baseline.value = contentOf(draft.value)
  priceTexts.value = {}
  touched.value = new Set()
  submitted.value = false
  newProductIds.value = new Set()
  confirmDiscard.value = false
  galleryProductId.value = null
  notice.value = null
  if (!draft.value.categories.some(category => category.id === selectedCategoryId.value)) {
    selectedCategoryId.value = draft.value.categories[0]?.id ?? ARCHIVE
  }
  selectFirstProduct()
}

const priceTextIssues = computed<CatalogIssue[]>(() =>
  Object.entries(priceTexts.value)
    .filter(([key, text]) => isPriceKeyAlive(key) && text.trim() !== '' && parseEuroToCents(text) === null)
    .map(([key]) => ({ key, message: 'Bitte einen Betrag wie 4,50 eingeben.' })),
)

function isPriceKeyAlive(key: string): boolean {
  const [, productId, kind, extraId] = key.split(':')
  const product = draft.value.products.find(entry => entry.productId === productId)
  if (!product) return false
  return kind === 'price' || product.extras.some(extra => extra.id === extraId)
}

const issues = computed<CatalogIssue[]>(() => {
  const textKeys = new Set(priceTextIssues.value.map(issue => issue.key))
  return [
    ...priceTextIssues.value,
    ...validateCatalog(draft.value).filter(issue => !textKeys.has(issue.key)),
  ]
})

const issueMap = computed(() => {
  const map = new Map<string, string>()
  for (const issue of issues.value) if (!map.has(issue.key)) map.set(issue.key, issue.message)
  return map
})

const dirty = computed(() => contentOf(draft.value) !== baseline.value || priceTextIssues.value.length > 0)

function fieldError(key: string): string | undefined {
  if (!submitted.value && !touched.value.has(key)) return undefined
  return issueMap.value.get(key)
}

function touch(key: string): void {
  if (touched.value.has(key)) return
  touched.value = new Set(touched.value).add(key)
}

function productHasIssue(productId: string): boolean {
  return submitted.value && issues.value.some(issue => issue.key.startsWith(`product:${productId}:`))
}

function categoryHasIssue(categoryId: string): boolean {
  if (!submitted.value) return false
  return issues.value.some(issue => issue.key.startsWith(`category:${categoryId}:`))
    || draft.value.products.some(product => product.categoryId === categoryId && !product.archived && productHasIssue(product.productId))
}

const categoryIndex = computed(() => new Map(draft.value.categories.map((category, index) => [category.id, index])))
const selectedCategory = computed(() => draft.value.categories.find(category => category.id === selectedCategoryId.value))
const archivedProducts = computed(() => draft.value.products.filter(product => product.archived))

const listedProducts = computed(() =>
  selectedCategoryId.value === ARCHIVE
    ? archivedProducts.value
    : draft.value.products.filter(product => product.categoryId === selectedCategoryId.value && !product.archived),
)

const product = computed(() => draft.value.products.find(entry => entry.productId === selectedProductId.value))

function activeCount(categoryId: string): number {
  return draft.value.products.filter(entry => entry.categoryId === categoryId && !entry.archived).length
}

function categoryLabel(categoryId: string): string {
  const label = draft.value.categories.find(category => category.id === categoryId)?.label.trim()
  return label || 'Ohne Namen'
}

function toneFor(entry: CatalogProduct) {
  return toneStyle(resolveTone(entry.buttonColor, categoryIndex.value.get(entry.categoryId) ?? 0))
}

function displayName(entry: CatalogProduct): string {
  return buttonLabelOf(entry).trim() || 'Neuer Artikel'
}

function selectFirstProduct(): void {
  selectedProductId.value = listedProducts.value[0]?.productId ?? null
}

function selectCategory(id: string): void {
  selectedCategoryId.value = id
  selectFirstProduct()
}

function selectProduct(id: string): void {
  selectedProductId.value = id
}

// --- Warengruppen -----------------------------------------------------------

function addCategory(): void {
  const id = createUniqueId('gruppe', draft.value.categories.map(category => category.id))
  draft.value.categories.push({ id, label: '' })
  selectCategory(id)
  nextTick(() => categoryInput.value?.focus())
}

function renameCategory(value: string): void {
  if (!selectedCategory.value) return
  selectedCategory.value.label = value
  touch(issueKey.category(selectedCategory.value.id, 'label'))
}

function moveCategory(direction: -1 | 1): void {
  const index = draft.value.categories.findIndex(category => category.id === selectedCategoryId.value)
  draft.value.categories = moveItem(draft.value.categories, index, index + direction)
}

const categoryInUse = computed(() =>
  draft.value.products.some(entry => entry.categoryId === selectedCategoryId.value),
)

function removeCategory(): void {
  if (!selectedCategory.value || categoryInUse.value) return
  const index = draft.value.categories.findIndex(category => category.id === selectedCategoryId.value)
  draft.value.categories.splice(index, 1)
  selectCategory(draft.value.categories[Math.max(0, index - 1)]?.id ?? ARCHIVE)
}

// --- Artikel ------------------------------------------------------------------

function defaultVatRate(categoryId: string): VatRate {
  const rates = new Set(draft.value.products.filter(entry => entry.categoryId === categoryId).map(entry => entry.vatRate))
  return rates.size === 1 ? [...rates][0]! : 20
}

function toggleOpenPrice() {
  const item = product.value
  if (!item || item.extras.length || conditionsLocked.value) return
  item.openPrice = !item.openPrice
  if (item.openPrice) {
    if (checkPrice(item.unitPriceCents, 1, 'Preis')) {
      item.unitPriceCents = props.catalog.products.find(p => p.productId === item.productId)?.unitPriceCents ?? 1
    }
    delete priceTexts.value[issueKey.product(item.productId, 'price')]
  }
}

function addProduct(): void {
  const categoryId = selectedCategory.value?.id ?? draft.value.categories[0]?.id
  if (!categoryId) return
  const vatRate = defaultVatRate(categoryId)
  const productId = createUniqueId('artikel', draft.value.products.map(entry => entry.productId))
  draft.value.products.push({
    productId,
    name: '',
    unitPriceCents: 0,
    categoryId,
    vatRate,
    vatRateWithExtras: vatRate,
    extras: [],
    buttonLabel: '',
    buttonColor: 'auto',
    buttonArt: 'auto',
    visible: true,
    archived: false,
  })
  priceTexts.value = { ...priceTexts.value, [issueKey.product(productId, 'price')]: '' }
  newProductIds.value = new Set(newProductIds.value).add(productId)
  selectedCategoryId.value = categoryId
  selectedProductId.value = productId
  notice.value = null
  nextTick(() => nameInput.value?.focus())
}

function discardNewProduct(): void {
  const current = product.value
  if (!current || !newProductIds.value.has(current.productId)) return
  const index = listedProducts.value.findIndex(entry => entry.productId === current.productId)
  draft.value.products = draft.value.products.filter(entry => entry.productId !== current.productId)
  selectedProductId.value = listedProducts.value[Math.min(index, listedProducts.value.length - 1)]?.productId ?? null
}

function setArchived(archived: boolean): void {
  const current = product.value
  if (!current) return
  const index = listedProducts.value.findIndex(entry => entry.productId === current.productId)
  current.archived = archived
  notice.value = archived
    ? { text: `„${displayName(current)}“ archiviert. Bisherige Verkäufe bleiben unverändert.`, undoProductId: current.productId }
    : { text: `„${displayName(current)}“ ist wieder im Sortiment.` }
  if (archived) {
    selectedProductId.value = listedProducts.value[Math.min(index, listedProducts.value.length - 1)]?.productId ?? null
  } else {
    selectedCategoryId.value = current.categoryId
  }
}

function undoArchive(): void {
  const entry = draft.value.products.find(candidate => candidate.productId === notice.value?.undoProductId)
  if (!entry) return
  entry.archived = false
  selectedCategoryId.value = entry.categoryId
  selectedProductId.value = entry.productId
  notice.value = null
}

function moveProduct(productId: string, direction: -1 | 1): void {
  draft.value.products = moveProductWithinCategory(draft.value.products, productId, direction, selectedCategoryId.value === ARCHIVE)
}

function canMove(productId: string, direction: -1 | 1): boolean {
  const index = listedProducts.value.findIndex(entry => entry.productId === productId)
  return selectedCategoryId.value !== ARCHIVE && index + direction >= 0 && index + direction < listedProducts.value.length
}

function toggleVisible(entry: CatalogProduct): void {
  entry.visible = !entry.visible
}

function setName(value: string): void {
  if (!product.value) return
  product.value.name = value
  touch(issueKey.product(product.value.productId, 'name'))
}

function setButtonLabel(value: string): void {
  if (!product.value) return
  product.value.buttonLabel = value
  touch(issueKey.product(product.value.productId, 'buttonLabel'))
}

function setProductCategory(categoryId: string): void {
  if (!product.value || product.value.categoryId === categoryId) return
  const current = product.value
  // Beim Wechsel ans Ende der neuen Warengruppe stellen.
  draft.value.products = [...draft.value.products.filter(entry => entry !== current), current]
  current.categoryId = categoryId
  if (!current.archived) selectedCategoryId.value = categoryId
}

function setVatRate(rate: VatRate): void {
  if (!product.value) return
  if (product.value.vatRateWithExtras === product.value.vatRate) product.value.vatRateWithExtras = rate
  product.value.vatRate = rate
}

function setColor(color: ButtonColor): void {
  if (product.value) product.value.buttonColor = color
}

const galleryProduct = computed(() => draft.value.products.find(entry => entry.productId === galleryProductId.value))

function openGallery(): void {
  if (!product.value || props.busy || galleryGuard.value) return
  galleryProductId.value = product.value.productId
  guardGalleryTransition()
}

/** Schließt nach Übernehmen, Abbrechen, Hintergrund oder Escape; Fokus zurück zum Editor. */
function closeGallery(): void {
  galleryProductId.value = null
  guardGalleryTransition()
  nextTick(() => dialog.value?.querySelector<HTMLButtonElement>('.symbol-button')?.focus())
}

/** Setzt das Symbol des Artikels in der offenen Galerie (wirkt sofort auf die Vorschau). */
function setArt(art: ButtonArt): void {
  if (galleryProduct.value) galleryProduct.value.buttonArt = art
}

function artSummary(entry: CatalogProduct): string {
  if (entry.buttonArt !== 'auto') return ART_LABELS[entry.buttonArt]
  const auto = resolveArtKey(entry.productId, entry.name)
  return `Automatisch (${ART_LABELS[auto]})`
}

function priceText(key: string, cents: number): string {
  const text = priceTexts.value[key]
  if (text !== undefined) return text
  return Number.isSafeInteger(cents) && cents >= 0 ? centsToEuroInput(cents) : ''
}

function setPrice(key: string, text: string, apply: (cents: number) => void): void {
  priceTexts.value = { ...priceTexts.value, [key]: text }
  touch(key)
  const cents = text.trim() === '' ? 0 : parseEuroToCents(text)
  if (cents !== null) apply(cents)
}

function formatPriceField(key: string): void {
  touch(key)
  const text = priceTexts.value[key]
  if (text === undefined || text.trim() === '' || parseEuroToCents(text) === null) return
  const next = { ...priceTexts.value }
  delete next[key]
  priceTexts.value = next
}

// --- Extras -------------------------------------------------------------------

function addExtra(): void {
  const current = product.value
  if (!current || current.extras.length >= MAX_EXTRAS_PER_PRODUCT) return
  const id = createUniqueId('extra', current.extras.map(extra => extra.id))
  current.extras.push({ id, name: '', priceCents: 0 })
  nextTick(() => {
    const inputs = dialog.value?.querySelectorAll<HTMLInputElement>('.extra-name-input')
    inputs?.[inputs.length - 1]?.focus()
  })
}

function removeExtra(index: number): void {
  product.value?.extras.splice(index, 1)
}

function moveExtra(index: number, direction: -1 | 1): void {
  if (!product.value) return
  product.value.extras = moveItem(product.value.extras, index, index + direction)
}

function setExtraName(index: number, value: string): void {
  const extra = product.value?.extras[index]
  if (!extra || !product.value) return
  extra.name = value
  touch(issueKey.extra(product.value.productId, extra.id, 'name'))
}

// --- Speichern / Verwerfen ----------------------------------------------------

const visibleIssueCount = computed(() => (submitted.value ? issues.value.length : 0))

function revealIssue(issue: CatalogIssue): void {
  const [scope, id] = issue.key.split(':')
  if (scope === 'category' && id) {
    selectCategory(id)
    return
  }
  const entry = draft.value.products.find(candidate => candidate.productId === id)
  if (!entry) return
  selectedCategoryId.value = entry.archived ? ARCHIVE : entry.categoryId
  selectedProductId.value = entry.productId
}

function save(): void {
  if (props.busy || confirmDiscard.value) return
  submitted.value = true
  const first = issues.value[0]
  if (first) {
    revealIssue(first)
    nextTick(() => dialog.value?.querySelector<HTMLElement>('[aria-invalid="true"]')?.focus())
    return
  }
  const catalog = normalizeCatalog(draft.value)
  emit('save', { ...catalog, revision: props.catalog.revision })
}

function requestCancel(): void {
  if (props.busy) return
  if (dirty.value) {
    confirmDiscard.value = true
    nextTick(() => dialog.value?.querySelector<HTMLButtonElement>('.confirm button')?.focus())
    return
  }
  emit('cancel')
}

function discard(): void {
  if (props.busy) return
  confirmDiscard.value = false
  emit('cancel')
}

function onKeydown(event: KeyboardEvent): void {
  // Die offene Galerie verarbeitet Escape selbst.
  if (event.key !== 'Escape' || galleryProductId.value) return
  if (offers.value) { offers.value = false; return }
  event.stopPropagation()
  // Ein gehaltenes oder doppeltes Escape nach dem Schließen der Galerie schließt nicht den Editor.
  if (galleryGuard.value || event.repeat) return
  if (confirmDiscard.value) confirmDiscard.value = false
  else requestCancel()
}

watch(() => props.catalog, () => {
  if (!dirty.value) reset()
})

onMounted(() => {
  selectFirstProduct()
  window.addEventListener('keydown', onKeydown)
  window.addEventListener('keydown', galleryKeyGuard, true)
  window.addEventListener('keyup', galleryKeyGuard, true)
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
  window.removeEventListener('keydown', galleryKeyGuard, true)
  window.removeEventListener('keyup', galleryKeyGuard, true)
  clearTimeout(galleryGuardTimer)
  clearTimeout(destructiveTimer)
})
</script>

<template>
  <div
    ref="dialog"
    class="catalog-manager"
    role="dialog"
    aria-modal="true"
    aria-labelledby="catalog-manager-title"
    tabindex="-1"
  >
    <header class="cm-head" :inert="offers || confirmDiscard || !!galleryProduct">
      <div>
        <p class="eyebrow">Einstellungen</p>
        <h2 id="catalog-manager-title">Sortiment &amp; Kassentasten</h2>
      </div>
      <p class="status" aria-live="polite">
        <span v-if="busy">Wird gespeichert …</span>
        <span v-else-if="visibleIssueCount" class="status--error">
          <TriangleAlert :size="17" aria-hidden="true" />
          {{ visibleIssueCount === 1 ? '1 Feld prüfen' : `${visibleIssueCount} Felder prüfen` }}
        </span>
        <span v-else-if="dirty" class="status--dirty">Ungespeicherte Änderungen</span>
        <span v-else>Alles gespeichert</span>
      </p>
      <div class="head-actions">
        <button type="button" class="ui-button ui-secondary secondary-button" :disabled="busy" @click="offers = true">Aktionen</button>
        <button type="button" class="ui-button ui-secondary secondary-button cancel-button" :disabled="busy" @click="requestCancel">
          <X :size="19" aria-hidden="true" /> Schließen
        </button>
        <button type="button" class="ui-button ui-primary primary-button save-button" :disabled="busy || !dirty" @click="save">
          <Check :size="19" aria-hidden="true" /> {{ busy ? 'Speichert …' : 'Speichern' }}
        </button>
      </div>
    </header>

    <p v-if="error" class="banner banner--error" role="alert">{{ error }}</p>
    <p v-if="notice" class="banner banner--info" role="status">
      {{ notice.text }}
      <button v-if="notice.undoProductId" type="button" class="link-button" :disabled="busy" @click="undoArchive">
        Rückgängig
      </button>
    </p>

    <fieldset class="cm-body" :disabled="busy || confirmDiscard || offers" :inert="!!galleryProduct || offers">
      <legend class="sr-only">Sortiment bearbeiten</legend>

      <!-- Warengruppen -->
      <section class="column categories" aria-labelledby="cm-categories-title">
        <h3 id="cm-categories-title">Warengruppen</h3>
        <ol class="category-list">
          <li v-for="(category, index) in draft.categories" :key="category.id">
            <button
              type="button"
              class="category-row"
              :class="{ selected: category.id === selectedCategoryId, invalid: categoryHasIssue(category.id) }"
              :style="toneStyle(categoryTone(index))"
              :aria-pressed="category.id === selectedCategoryId"
              @click="selectCategory(category.id)"
            >
              <span class="swatch" aria-hidden="true" />
              <span class="row-label">{{ category.label.trim() || 'Neue Warengruppe' }}</span>
              <span class="count">{{ activeCount(category.id) }}</span>
            </button>
          </li>
        </ol>
        <button type="button" class="ghost-button add-category" :disabled="draft.categories.length >= MAX_CATEGORIES" @click="addCategory">
          <FolderPlus :size="19" aria-hidden="true" /> Warengruppe
        </button>
        <button
          type="button"
          class="category-row archive-row"
          :class="{ selected: selectedCategoryId === ARCHIVE }"
          :aria-pressed="selectedCategoryId === ARCHIVE"
          @click="selectCategory(ARCHIVE)"
        >
          <Archive :size="18" aria-hidden="true" />
          <span class="row-label">Archiv</span>
          <span class="count">{{ archivedProducts.length }}</span>
        </button>

        <div v-if="selectedCategory" class="category-editor">
          <label for="cm-category-label">Name der Warengruppe</label>
          <input
            class="ui-field"
            id="cm-category-label"
            ref="categoryInput"
            :value="selectedCategory.label"
            :aria-invalid="!!fieldError(issueKey.category(selectedCategory.id, 'label'))"
            aria-describedby="cm-category-error"
            autocomplete="off"
            placeholder="z. B. Getränke"
            @input="renameCategory(($event.target as HTMLInputElement).value)"
            @blur="touch(issueKey.category(selectedCategory.id, 'label'))"
          >
          <p v-if="fieldError(issueKey.category(selectedCategory.id, 'label'))" id="cm-category-error" class="field-error">
            {{ fieldError(issueKey.category(selectedCategory.id, 'label')) }}
          </p>
          <div class="button-row">
            <button
              type="button"
              class="icon-button"
              aria-label="Warengruppe nach oben"
              :disabled="draft.categories[0]?.id === selectedCategory.id"
              @click="moveCategory(-1)"
            >
              <ArrowUp :size="20" />
            </button>
            <button
              type="button"
              class="icon-button"
              aria-label="Warengruppe nach unten"
              :disabled="draft.categories[draft.categories.length - 1]?.id === selectedCategory.id"
              @click="moveCategory(1)"
            >
              <ArrowDown :size="20" />
            </button>
            <button
              type="button"
              class="icon-button danger"
              aria-label="Leere Warengruppe löschen"
              :title="categoryInUse ? 'Nur leere Warengruppen können gelöscht werden' : 'Warengruppe löschen'"
              :disabled="categoryInUse || destructiveLocked"
              @click="guarded(removeCategory)"
            >
              <Trash2 :size="20" />
            </button>
          </div>
          <p v-if="categoryInUse" class="hint">Enthält Artikel (auch archivierte) und kann daher nicht gelöscht werden.</p>
        </div>
      </section>

      <!-- Artikelliste -->
      <section class="column products" aria-labelledby="cm-products-title">
        <div class="column-head">
          <h3 id="cm-products-title">
            {{ selectedCategoryId === ARCHIVE ? 'Archivierte Artikel' : selectedCategory?.label.trim() || 'Neue Warengruppe' }}
          </h3>
          <button
            v-if="selectedCategoryId !== ARCHIVE"
            type="button"
            class="ui-button ui-primary primary-button add-product"
            :disabled="!selectedCategory || draft.products.length >= MAX_PRODUCTS"
            @click="addProduct"
          >
            <Plus :size="19" aria-hidden="true" /> Artikel
          </button>
        </div>
        <p v-if="listedProducts.length === 0" class="empty">
          {{ selectedCategoryId === ARCHIVE ? 'Keine archivierten Artikel.' : 'Noch keine Artikel. Tippen Sie auf „Artikel“, um einen anzulegen.' }}
        </p>
        <ol v-else class="product-list">
          <li
            v-for="entry in listedProducts"
            :key="entry.productId"
            class="product-row"
            :class="{ selected: entry.productId === selectedProductId, hidden: !entry.visible, invalid: productHasIssue(entry.productId) }"
          >
            <button
              type="button"
              class="product-select"
              :style="toneFor(entry)"
              :aria-pressed="entry.productId === selectedProductId"
              @click="selectProduct(entry.productId)"
            >
              <span class="swatch" aria-hidden="true" />
              <span class="row-text">
                <span class="row-label">{{ displayName(entry) }}</span>
                <span class="row-meta">
                  {{ entry.openPrice ? 'Freier Preis' : entry.unitPriceCents > 0 ? formatEuro(entry.unitPriceCents) : 'Preis fehlt' }}
                  <template v-if="selectedCategoryId === ARCHIVE"> · {{ categoryLabel(entry.categoryId) }}</template>
                  <template v-else-if="!entry.visible"> · ausgeblendet</template>
                  <template v-if="blockedIds.has(entry.productId)"> · in offener Bestellung</template>
                </span>
              </span>
            </button>
            <div v-if="selectedCategoryId !== ARCHIVE" class="row-actions">
              <button
                type="button"
                class="icon-button small"
                :aria-label="`${displayName(entry)} ${entry.visible ? 'ausblenden' : 'einblenden'}`"
                :aria-pressed="!entry.visible"
                @click="toggleVisible(entry)"
              >
                <Eye v-if="entry.visible" :size="18" />
                <EyeOff v-else :size="18" />
              </button>
              <button
                type="button"
                class="icon-button small"
                :aria-label="`${displayName(entry)} nach vorne`"
                :disabled="!canMove(entry.productId, -1)"
                @click="moveProduct(entry.productId, -1)"
              >
                <ArrowUp :size="18" />
              </button>
              <button
                type="button"
                class="icon-button small"
                :aria-label="`${displayName(entry)} nach hinten`"
                :disabled="!canMove(entry.productId, 1)"
                @click="moveProduct(entry.productId, 1)"
              >
                <ArrowDown :size="18" />
              </button>
            </div>
          </li>
        </ol>
      </section>

      <!-- Artikeleditor -->
      <section v-if="product" :key="product.productId" class="column editor" aria-labelledby="cm-editor-title">
        <div class="column-head">
          <h3 id="cm-editor-title">{{ newProductIds.has(product.productId) ? 'Neuer Artikel' : 'Artikel bearbeiten' }}</h3>
          <button
            v-if="newProductIds.has(product.productId)"
            type="button"
            class="ghost-button danger discard-draft-button"
            :disabled="destructiveLocked"
            @click="guarded(discardNewProduct)"
          >
            <Trash2 :size="18" aria-hidden="true" /> Entwurf löschen
          </button>
          <button
            v-else-if="product.archived"
            type="button"
            class="ghost-button restore-button"
            :disabled="destructiveLocked"
            @click="guarded(() => setArchived(false))"
          >
            <ArchiveRestore :size="18" aria-hidden="true" /> Wiederherstellen
          </button>
          <button
            v-else
            type="button"
            class="ghost-button archive-button"
            :disabled="destructiveLocked || conditionsLocked"
            @click="guarded(() => setArchived(true))"
          >
            <Archive :size="18" aria-hidden="true" /> Archivieren
          </button>
        </div>
        <p v-if="blockedIds.has(product.productId)" class="banner banner--warning blocked-notice" role="note">
          <TriangleAlert :size="18" aria-hidden="true" />
          <span>
            <strong>Steht in der offenen Bestellung.</strong>
            Name, Preis, Steuersätze, Extras und Archivieren sind gesperrt, bis Sie die Bestellung parken oder kassieren.
            Schließen Sie dazu die Sortimentsverwaltung. Symbol, Tastenfarbe, Beschriftung, Position und Sichtbarkeit bleiben änderbar.
          </span>
        </p>
        <p v-if="product.archived" class="banner banner--muted archived-notice">
          Archiviert – erscheint nicht in der Kasse. Nach dem Wiederherstellen ist der Artikel
          {{ product.visible ? 'wieder sichtbar' : 'weiterhin ausgeblendet' }}.
        </p>

        <div class="preview-wrap">
          <div class="preview-tile" :style="toneFor(product)" aria-hidden="true">
            <span class="preview-name">{{ displayName(product) }}</span>
            <span class="preview-price">{{ product.openPrice ? 'Freier Preis' : formatEuro(product.unitPriceCents) }}</span>
            <ProductArt class="preview-art" :product-id="product.productId" :name="product.name" :art="product.buttonArt" />
          </div>
          <div class="preview-actions">
            <button
              type="button"
              class="ui-button ui-secondary secondary-button symbol-button"
              aria-haspopup="dialog"
              aria-describedby="cm-symbol-summary"
              @click="openGallery"
            >
              <ImagePlus :size="19" aria-hidden="true" /> Symbol ändern
            </button>
            <span id="cm-symbol-summary" class="symbol-summary">Symbol: {{ artSummary(product) }}</span>
            <button
              v-if="!product.archived"
              type="button"
              class="toggle"
              :class="{ on: product.visible }"
              role="switch"
              :aria-checked="product.visible"
              @click="toggleVisible(product)"
            >
              <span class="knob" aria-hidden="true" />
              {{ product.visible ? 'In der Kasse sichtbar' : 'Ausgeblendet' }}
            </button>
          </div>
        </div>

        <div class="field">
          <label for="cm-name">Artikelname <span class="req">Pflicht</span></label>
          <input
            class="ui-field"
            id="cm-name"
            ref="nameInput"
            :value="product.name"
            :disabled="conditionsLocked"
            :aria-invalid="!!fieldError(issueKey.product(product.productId, 'name'))"
            aria-describedby="cm-name-error"
            autocomplete="off"
            placeholder="z. B. Kebab Box"
            @input="setName(($event.target as HTMLInputElement).value)"
            @blur="touch(issueKey.product(product.productId, 'name'))"
          >
          <p v-if="fieldError(issueKey.product(product.productId, 'name'))" id="cm-name-error" class="field-error">
            {{ fieldError(issueKey.product(product.productId, 'name')) }}
          </p>
        </div>

        <div class="field-pair">
          <div class="field">
            <label for="cm-price">{{ product.openPrice ? 'Freier Preis' : 'Preis brutto' }} <span v-if="!product.openPrice" class="req">Pflicht</span></label>
            <div class="money">
              <span v-if="!product.openPrice" aria-hidden="true">€</span>
              <span class="open-label" v-if="product.openPrice">Bei Verkauf</span>
              <input v-else
                class="ui-field"
                id="cm-price"
                :disabled="conditionsLocked || product.openPrice"
                :value="priceText(issueKey.product(product.productId, 'price'), product.unitPriceCents)"
                :aria-invalid="!!fieldError(issueKey.product(product.productId, 'price'))"
                aria-describedby="cm-price-error"
                inputmode="decimal"
                autocomplete="off"
                placeholder="0,00"
                @input="setPrice(issueKey.product(product.productId, 'price'), ($event.target as HTMLInputElement).value, cents => { product!.unitPriceCents = cents })"
                @blur="formatPriceField(issueKey.product(product.productId, 'price'))"
              >
            </div>
            <p v-if="fieldError(issueKey.product(product.productId, 'price'))" id="cm-price-error" class="field-error">
              {{ fieldError(issueKey.product(product.productId, 'price')) }}
            </p>
          </div>
          <div class="field">
            <label for="cm-button-label">Tastenbeschriftung</label>
            <input
              class="ui-field"
              id="cm-button-label"
              :value="product.buttonLabel"
              :placeholder="product.name.trim() || 'wie Artikelname'"
              :aria-invalid="!!fieldError(issueKey.product(product.productId, 'buttonLabel'))"
              aria-describedby="cm-button-label-error"
              autocomplete="off"
              @input="setButtonLabel(($event.target as HTMLInputElement).value)"
            >
            <p v-if="fieldError(issueKey.product(product.productId, 'buttonLabel'))" id="cm-button-label-error" class="field-error">
              {{ fieldError(issueKey.product(product.productId, 'buttonLabel')) }}
            </p>
          </div>
        </div>

        <div class="field">
          <span id="cm-category-group" class="label">Warengruppe</span>
          <div class="chips" role="radiogroup" aria-labelledby="cm-category-group">
            <button
              v-for="category in draft.categories"
              :key="category.id"
              type="button"
              class="chip"
              role="radio"
              :aria-checked="product.categoryId === category.id"
              @click="setProductCategory(category.id)"
            >
              {{ category.label.trim() || 'Neue Warengruppe' }}
            </button>
          </div>
          <p v-if="submitted && issueMap.get(issueKey.product(product.productId, 'category'))" class="field-error">
            {{ issueMap.get(issueKey.product(product.productId, 'category')) }}
          </p>
        </div>

        <div class="field-pair">
          <div class="field">
            <span id="cm-vat" class="label">USt-Satz</span>
            <div class="segmented" role="radiogroup" aria-labelledby="cm-vat">
              <button
                v-for="rate in VAT_RATES"
                :key="rate"
                type="button"
                role="radio"
                :aria-checked="product.vatRate === rate"
                :disabled="conditionsLocked"
                @click="setVatRate(rate)"
              >
                {{ formatVatRate(rate) }}
              </button>
            </div>
          </div>
          <div class="field">
            <span id="cm-vat-extras" class="label">USt-Satz mit Extras</span>
            <div class="segmented" role="radiogroup" aria-labelledby="cm-vat-extras">
              <button
                v-for="rate in VAT_RATES"
                :key="rate"
                type="button"
                role="radio"
                :aria-checked="product.vatRateWithExtras === rate"
                :disabled="conditionsLocked"
                @click="product.vatRateWithExtras = rate"
              >
                {{ formatVatRate(rate) }}
              </button>
            </div>
          </div>
        </div>
        <p class="hint">Mit Extras gilt der zweite Satz, z. B. Gebäck unbelegt 4,9 %, mit Belag 10 %.</p>

        <div class="field">
          <span id="cm-color" class="label">Tastenfarbe</span>
          <div class="colors" role="radiogroup" aria-labelledby="cm-color">
            <button
              v-for="color in BUTTON_COLORS"
              :key="color"
              type="button"
              class="color-option"
              role="radio"
              :aria-checked="product.buttonColor === color"
              :style="toneStyle(resolveTone(color, categoryIndex.get(product.categoryId) ?? 0))"
              @click="setColor(color)"
            >
              <span class="color-dot" :class="{ auto: color === 'auto' }" aria-hidden="true">
                <Check v-if="product.buttonColor === color" :size="16" :stroke-width="3" />
              </span>
              {{ COLOR_LABELS[color] }}
            </button>
          </div>
        </div>

        <div class="field extras">
          <div class="extras-head">
            <label v-if="!product.extras.length" class="price-toggle">
              <input class="ui-check" type="checkbox" :checked="!!product.openPrice" :disabled="conditionsLocked"
                @change="toggleOpenPrice"> Freier Preis
            </label>
            <span id="cm-extras" class="label">Extras &amp; Beilagen <span class="hint-inline">{{ product.extras.length }} / {{ MAX_EXTRAS_PER_PRODUCT }}</span></span>
            <button
              type="button"
              class="ghost-button add-extra"
              :disabled="conditionsLocked || product.openPrice || product.extras.length >= MAX_EXTRAS_PER_PRODUCT"
              @click="addExtra"
            >
              <Plus :size="18" aria-hidden="true" /> Extra
            </button>
          </div>
          <p v-if="product.openPrice" class="hint">Text und Preis werden beim Verkauf eingegeben.</p>
          <p v-else-if="product.extras.length === 0" class="hint">Keine Extras. Beispiele: Extra Käse + 1,00 €, Scharf kostenlos.</p>
          <ol v-else class="extra-list" aria-labelledby="cm-extras">
            <li v-for="(extra, index) in product.extras" :key="extra.id" class="extra-row">
              <fieldset class="extra-fields" :disabled="conditionsLocked">
                <legend class="sr-only">Extra {{ index + 1 }}</legend>
                <input
                  class="ui-field extra-name-input"
                  :value="extra.name"
                  :aria-label="`Name von Extra ${index + 1}`"
                  :aria-invalid="!!fieldError(issueKey.extra(product.productId, extra.id, 'name'))"
                  autocomplete="off"
                  placeholder="z. B. Extra Käse"
                  @input="setExtraName(index, ($event.target as HTMLInputElement).value)"
                  @blur="touch(issueKey.extra(product.productId, extra.id, 'name'))"
                >
                <div class="money small">
                  <span aria-hidden="true">+ €</span>
                  <input
                    class="ui-field"
                    :value="priceText(issueKey.extra(product.productId, extra.id, 'price'), extra.priceCents)"
                    :aria-label="`Aufpreis von Extra ${index + 1}`"
                    :aria-invalid="!!fieldError(issueKey.extra(product.productId, extra.id, 'price'))"
                    inputmode="decimal"
                    autocomplete="off"
                    placeholder="0,00"
                    @input="setPrice(issueKey.extra(product.productId, extra.id, 'price'), ($event.target as HTMLInputElement).value, cents => { extra.priceCents = cents })"
                    @blur="formatPriceField(issueKey.extra(product.productId, extra.id, 'price'))"
                  >
                </div>
                <button type="button" class="icon-button small" :aria-label="`Extra ${index + 1} nach oben`" :disabled="index === 0" @click="moveExtra(index, -1)">
                  <ArrowUp :size="18" />
                </button>
                <button
                  type="button"
                  class="icon-button small"
                  :aria-label="`Extra ${index + 1} nach unten`"
                  :disabled="index === product.extras.length - 1"
                  @click="moveExtra(index, 1)"
                >
                  <ArrowDown :size="18" />
                </button>
                <button type="button" class="icon-button small danger" :aria-label="`Extra ${index + 1} entfernen`" :disabled="destructiveLocked" @click="guarded(() => removeExtra(index))">
                  <Trash2 :size="18" />
                </button>
              </fieldset>
              <p
                v-for="key in [issueKey.extra(product.productId, extra.id, 'name'), issueKey.extra(product.productId, extra.id, 'price'), issueKey.extra(product.productId, extra.id, 'id')]"
                v-show="fieldError(key)"
                :key="key"
                class="field-error"
              >
                {{ fieldError(key) }}
              </p>
            </li>
          </ol>
          <p v-if="fieldError(issueKey.product(product.productId, 'extras'))" class="field-error">
            {{ fieldError(issueKey.product(product.productId, 'extras')) }}
          </p>
        </div>
      </section>
      <section v-else class="column editor editor--empty">
        <p>Wählen Sie links einen Artikel oder legen Sie einen neuen an.</p>
      </section>
    </fieldset>

    <OffersEditor v-if="offers" :catalog="draft" @close="offers = false" @apply="value => { draft.bundles = value; offers = false }" />
    <SymbolGallery
      v-if="galleryProduct && !confirmDiscard"
      :key="galleryProduct.productId"
      :product-id="galleryProduct.productId"
      :name="galleryProduct.name"
      :label="displayName(galleryProduct)"
      :price-cents="galleryProduct.unitPriceCents"
      :open-price="galleryProduct.openPrice"
      :model-value="galleryProduct.buttonArt"
      :tone-style="toneFor(galleryProduct)"
      @update:model-value="setArt"
      @close="closeGallery"
    />
    <div v-if="galleryGuard" class="tap-shield" aria-hidden="true" />

    <div v-if="confirmDiscard" class="confirm-backdrop">
      <section class="confirm" role="alertdialog" aria-modal="true" aria-labelledby="cm-discard-title" aria-describedby="cm-discard-text">
        <h3 id="cm-discard-title">Änderungen verwerfen?</h3>
        <p id="cm-discard-text">Alle ungespeicherten Änderungen am Sortiment gehen verloren.</p>
        <div class="button-row">
          <button type="button" class="ui-button ui-secondary secondary-button keep-button" @click="confirmDiscard = false">Weiter bearbeiten</button>
          <button type="button" class="ui-button ui-danger danger-button discard-button" @click="discard">Verwerfen</button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.catalog-manager {
  --control-height: 48px;
  --ink: #122840;
  --muted: #53687f;
  --line: #dde4ed;
  --primary: #175cd3;
  position: fixed;
  inset: 0;
  z-index: 40;
  display: flex;
  flex-direction: column;
  background: #f3f6fa;
  color: var(--ink);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
  outline: none;
  user-select: none;
  -webkit-user-select: none;
}
.catalog-manager * { box-sizing: border-box; }
.catalog-manager :is(h2, h3, p, ol) { margin: 0; }
ol { padding: 0; list-style: none; }
input { user-select: text; -webkit-user-select: text; }
.sr-only {
  position: absolute; width: 1px; height: 1px; padding: 0; margin: -1px;
  overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; border: 0;
}

.cm-head {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 12px 18px;
  background: white;
  border-bottom: 1px solid var(--line);
}
.eyebrow { color: var(--muted); font-size: .78rem; font-weight: 750; letter-spacing: .04em; text-transform: uppercase; }
h2 { font-size: 1.35rem; letter-spacing: -.03em; }
h3 { font-size: 1.02rem; letter-spacing: -.01em; }
.status { margin-left: auto !important; color: var(--muted); font-size: .92rem; font-weight: 650; }
.status span { display: inline-flex; align-items: center; gap: 6px; }
.status--error { color: #a52a2a; }
.status--dirty { color: #8a5200; }
.head-actions, .button-row { display: flex; gap: 8px; }

button:where(:not(.ui-button)) {
  font: inherit;
  color: inherit;
  cursor: pointer;
  touch-action: manipulation;
  -webkit-tap-highlight-color: transparent;
}
button:where(:not(.ui-button)):disabled { cursor: default; opacity: .55; }
button:focus-visible, input:focus-visible {
  outline: 3px solid var(--primary);
  outline-offset: 2px;
}
.ghost-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-height: 44px;
  padding: 0 12px;
  border: 1px dashed #b9c9dc;
  border-radius: 12px;
  background: transparent;
  color: #1e4b86;
  font-weight: 750;
  white-space: nowrap;
}
.ghost-button.danger, .icon-button.danger { color: #a52a2a; }
.icon-button {
  display: grid;
  place-items: center;
  min-width: 46px;
  min-height: 46px;
  border: 1px solid #d5e0ed;
  border-radius: 11px;
  background: white;
  color: #2b4766;
}
.icon-button.small { min-width: 42px; min-height: 42px; }
.link-button { border: none; background: none; padding: 4px 6px; color: var(--primary); font-weight: 750; text-decoration: underline; }

.banner { margin: 10px 18px 0 !important; padding: 10px 14px; border-radius: 11px; font-size: .94rem; font-weight: 650; }
.banner--error { background: #ffebeb; color: #942627; }
.banner--info { background: #e9f2ff; color: #1b4d8c; display: flex; align-items: center; gap: 8px; }
.banner--muted { margin: 0 !important; background: #eef1f5; color: var(--muted); }
.banner--warning {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  margin: 0 !important;
  background: #fff1d6;
  color: #6b4100;
  font-weight: 600;
  line-height: 1.35;
}
.banner--warning svg { flex: none; margin-top: 2px; }

.cm-body {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: grid;
  grid-template-columns: minmax(180px, 200px) minmax(270px, 330px) minmax(0, 1fr);
  gap: 12px;
  margin: 0;
  padding: 12px 18px 16px;
  border: none;
}
.column {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 14px;
  border: 1px solid var(--line);
  border-radius: 16px;
  background: white;
}
.column-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; min-height: 44px; }
.column-head h3 { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }

.category-list, .product-list { display: flex; flex-direction: column; gap: 6px; }
.category-row, .product-select {
  --tile: #eef2f7;
  --border: #d5e0ed;
  --accent: #53687f;
  display: flex;
  align-items: center;
  gap: 10px;
  width: 100%;
  min-height: 50px;
  padding: 6px 12px;
  border: 1px solid transparent;
  border-radius: 12px;
  background: #f6f8fb;
  text-align: left;
}
.category-row.selected, .product-row.selected .product-select {
  border-color: var(--primary);
  background: #eaf2ff;
  box-shadow: inset 0 0 0 1px var(--primary);
}
.category-row.invalid, .product-row.invalid .product-select { border-color: #d24b42; }
.swatch {
  flex: none;
  width: 22px;
  height: 22px;
  border-radius: 7px;
  background: var(--tile);
  border: 2px solid var(--accent);
}
.row-label {
  flex: 1;
  min-width: 0;
  font-weight: 700;
  line-height: 1.15;
  overflow: hidden;
  overflow-wrap: anywhere;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
}
.count { color: var(--muted); font-size: .88rem; font-weight: 700; }
.archive-row { color: var(--muted); }
.add-category { width: 100%; padding-inline: 6px; }
.add-category svg { flex: none; }
.category-editor .button-row { gap: 6px; }

.category-editor {
  display: flex;
  flex-direction: column;
  gap: 7px;
  padding-top: 12px;
  border-top: 1px solid var(--line);
}
.hint, .empty { color: var(--muted); font-size: .88rem; }
.empty { padding: 18px 4px; }

.product-row { display: flex; align-items: center; gap: 6px; }
.product-row .product-select { flex: 1; min-width: 0; }
.product-row.hidden .row-label { color: var(--muted); text-decoration: line-through; }
.row-text { display: flex; flex-direction: column; min-width: 0; }
.row-meta { color: var(--muted); font-size: .85rem; font-weight: 600; }
.row-actions { display: flex; gap: 3px; }
.row-actions .icon-button.small { min-width: 40px; }

label, .label { display: inline-flex; align-items: center; gap: 6px; font-size: .9rem; font-weight: 750; }
.req { color: var(--muted); font-size: .75rem; font-weight: 650; }
.hint-inline { color: var(--muted); font-weight: 600; }
input[aria-invalid="true"] { border-color: #d24b42; background: #fff6f5; }
.field { display: flex; flex-direction: column; gap: 6px; min-width: 0; }
.field-pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 12px; }
.field-error { color: #a52a2a; font-size: .86rem; font-weight: 650; }
.money { position: relative; display: flex; align-items: center; }
.money span { position: absolute; left: 12px; color: var(--muted); font-weight: 700; pointer-events: none; }
.money .open-label { position: static; line-height: var(--control-height); }
.money input { padding-left: 30px; text-align: right; font-weight: 700; }
.money.small { flex: none; width: 170px; }
.money.small input { padding-left: 42px; }

.preview-wrap { display: flex; align-items: center; gap: 14px; }
.preview-actions { display: flex; flex-direction: column; align-items: flex-start; gap: 6px; min-width: 0; flex: 1 0 52%; }
.symbol-summary { color: var(--muted); font-size: .85rem; font-weight: 650; overflow-wrap: anywhere; line-height: 17px; min-height: 34px; }
.preview-tile {
  /* Name und Illustration teilen sich die erste Zeile, der Preis hat die
     ganze zweite Zeile: auch 1.000.000,00 € bleibt frei lesbar. */
  display: grid;
  grid-template-columns: minmax(0, 1fr) 44px;
  align-content: center;
  align-items: center;
  column-gap: 4px;
  row-gap: 4px;
  width: 190px;
  min-height: 82px;
  padding: 8px;
  border: 1px solid var(--border);
  border-radius: 13px;
  background: var(--tile);
}
.preview-name { grid-area: 1 / 1; font-size: 1.08rem; font-weight: 750; line-height: 1.12; overflow-wrap: anywhere; }
.preview-art { grid-area: 1 / 2; width: 44px; height: 44px; }
.preview-price { grid-area: 2 / 1 / 3 / 3; color: var(--accent); font-weight: 700; white-space: nowrap; }

.toggle {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-height: 48px;
  padding: 0 14px 0 8px;
  border: 1px solid #d5e0ed;
  border-radius: 999px;
  background: #f6f8fb;
  font-weight: 700;
}
.knob {
  position: relative;
  flex-shrink: 0;
  width: 44px;
  height: 26px;
  border-radius: 999px;
  background: #b8c4d3;
  transition: background .15s;
}
.knob::after {
  content: '';
  position: absolute;
  top: 3px;
  left: 3px;
  width: 20px;
  height: 20px;
  border-radius: 50%;
  background: white;
  transition: transform .15s;
}
.toggle.on .knob { background: #18865a; }
.toggle.on .knob::after { transform: translateX(18px); }

.chips { display: flex; flex-wrap: wrap; gap: 6px; }
.chip, .segmented button, .color-option {
  min-height: 46px;
  padding: 0 14px;
  border: 1px solid #d5e0ed;
  border-radius: 11px;
  background: #f6f8fb;
  font-weight: 700;
}
.chip[aria-checked="true"], .segmented button[aria-checked="true"] {
  border-color: var(--primary);
  background: var(--primary);
  color: white;
}
.segmented { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 4px; }
.segmented button { padding: 0 6px; }

.colors { display: grid; grid-template-columns: repeat(auto-fill, minmax(100px, 1fr)); gap: 6px; }
.color-option {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 8px;
  line-height: 1.1;
  background: var(--tile);
  border-color: var(--border);
  text-align: left;
  font-size: .92rem;
}
.color-option[aria-checked="true"] { box-shadow: 0 0 0 2px white, 0 0 0 4px var(--accent); }
.color-dot {
  display: grid;
  place-items: center;
  flex: none;
  width: 26px;
  height: 26px;
  border-radius: 50%;
  background: var(--accent);
  color: white;
}
.color-dot.auto { background: conic-gradient(#e07b2c 0 25%, #2f78d6 0 50%, #1c9a68 0 75%, #b83b6b 0); }

.extras { padding-top: 10px; border-top: 1px solid var(--line); }
.extras-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
.extra-list { display: flex; flex-direction: column; gap: 8px; }
.extra-row { container-type: inline-size; display: flex; flex-direction: column; gap: 4px; }
.extra-fields { display: flex; align-items: center; gap: 6px; min-width: 0; margin: 0; padding: 0; border: none; }
.extra-fields .extra-name-input { flex: 1; min-width: 0; }
@container (max-width: 460px) {
  .extra-fields { flex-wrap: wrap; }
  .extra-fields .extra-name-input { flex-basis: 100%; }
  .money.small { flex: 1 0 170px; }
}

.editor--empty { align-items: center; justify-content: center; color: var(--muted); text-align: center; }

.tap-shield { position: fixed; inset: 0; z-index: 99; touch-action: none; }
.confirm-backdrop {
  position: absolute;
  inset: 0;
  z-index: 2;
  display: grid;
  place-items: center;
  padding: 16px;
  background: rgb(18 40 64 / .45);
}
.confirm {
  display: flex;
  flex-direction: column;
  gap: 12px;
  width: min(420px, 100%);
  padding: 22px;
  border-radius: 18px;
  background: white;
  box-shadow: 0 20px 60px rgb(18 40 64 / .28);
}
.confirm h3 { font-size: 1.25rem; }
.confirm p { color: var(--muted); }
.confirm .button-row { justify-content: flex-end; margin-top: 6px; }

@media (min-width: 901px) and (max-width: 1000px) {
  .cm-body { grid-template-columns: 192px 300px minmax(0, 1fr); gap: 8px; padding-inline: 10px; }
  .column { padding: 10px; }
  .product-row .product-select { gap: 6px; padding-inline: 5px; }
}
@media (max-width: 900px) {
  .cm-body { grid-template-columns: 1fr; overflow-y: auto; }
  .column { overflow: visible; }
  .cm-head { flex-wrap: wrap; }
}

.price-toggle { display: flex; align-items: center; gap: 8px; min-height: 52px; }
</style>
