import products from './products.json'
import { trimVisibleText } from './visibleText'

/** Stabile, frei vergebene ID einer Warengruppe. */
export type CategoryId = string

/** Österreichischer Umsatzsteuersatz in Prozent. */
export type VatRate = 4.9 | 10 | 20

/** Auswählbare Steuersätze in der Reihenfolge der Oberfläche. */
export const VAT_RATES: readonly VatRate[] = [4.9, 10, 20]

/** Auswählbares Extra eines Produkts mit eigenem Preis in ganzzahligen Cent. */
export type ProductExtra = {
  id: string
  name: string
  priceCents: number
}

export type ProductCategory = {
  id: CategoryId
  label: string
}

export type Product = {
  openPrice?: boolean
  productId: string
  name: string
  unitPriceCents: number
  categoryId: CategoryId
  vatRate: VatRate
  /** Steuersatz, sobald mindestens ein Extra gewählt ist. Fehlt er, gilt vatRate. */
  vatRateWithExtras?: VatRate
  extras: ProductExtra[]
}

export type ButtonColor = 'auto' | 'orange' | 'blue' | 'green' | 'rose' | 'violet' | 'yellow'

export const BUTTON_COLORS: readonly ButtonColor[] = ['auto', 'orange', 'blue', 'green', 'rose', 'violet', 'yellow']

/** Farben, die „auto“ je nach Position der Warengruppe annimmt. */
export const AUTO_CATEGORY_COLORS: readonly Exclude<ButtonColor, 'auto'>[] = ['orange', 'blue', 'green', 'rose', 'violet', 'yellow']

/** Schlüssel der 16 lokal gezeichneten Artikelsymbole (siehe ProductArt.vue). */
export const BUTTON_ART_KEYS = [
  'kaesekrainer', 'bosna', 'duerum', 'falafel-duerum', 'pommes', 'leberkaes-semmel',
  'ayran', 'mineralwasser', 'almdudler', 'cola', 'apfelsaft-gespritzt', 'radler',
  'kornspitz', 'apfelstrudel', 'erdaepfelsalat', 'kaffee',
] as const

export type ButtonArtKey = typeof BUTTON_ART_KEYS[number]

/** Symbol der Kassentaste: 'auto' wählt es anhand von Artikelname und ID. */
export type ButtonArt = 'auto' | ButtonArtKey

export function isButtonArt(value: unknown): value is ButtonArt {
  return value === 'auto' || (BUTTON_ART_KEYS as readonly unknown[]).includes(value)
}

/** Fehlende oder unbekannte Werte bedeuten 'auto'. */
export function buttonArtOf(product: { buttonArt?: unknown }): ButtonArt {
  return isButtonArt(product.buttonArt) ? product.buttonArt : 'auto'
}

export type CatalogProduct = Product & {
  /** Beschriftung der Kassentaste; leer bedeutet Artikelname. */
  buttonLabel: string
  buttonColor: ButtonColor
  /** Manuell gewähltes Symbol; 'auto' bzw. fehlend nutzt die automatische Zuordnung. */
  buttonArt: ButtonArt
  visible: boolean
  archived: boolean
  vatRateWithExtras: VatRate
}

/**
 * Lokal gespeichertes Sortiment. Die Reihenfolge der Arrays bestimmt die
 * Position der Warengruppen und der Tasten innerhalb ihrer Warengruppe.
 */
export type BundleItem = { productId: string, name: string, priceCents: number, vatRate: VatRate }
export type Bundle = {
  id: string, name: string, categoryId: string, buttonLabel: string, buttonColor: ButtonColor,
  buttonArt: ButtonArt, visible: boolean, archived: boolean, priceCents: number, items: BundleItem[]
}

export type Catalog = {
  bundles?: Bundle[]
  revision: number
  categories: ProductCategory[]
  products: CatalogProduct[]
}

/** Grenzen entsprechen den Prüfungen in src-tauri/src/store.rs. */
export const MAX_PRICE_CENTS = 100_000_000
export const MAX_EXTRAS_PER_PRODUCT = 50
export const MAX_NAME_BYTES = 200
export const MAX_ID_BYTES = 200
export const MAX_CATEGORIES = 100
export const MAX_PRODUCTS = 2000

export const PRODUCT_CATEGORIES: readonly ProductCategory[] = [
  { id: 'speisen', label: 'Speisen' },
  { id: 'getraenke', label: 'Getränke' },
  { id: 'snacks', label: 'Snacks & Süßes' },
]

/** Bestehende Ausnahmen beim Steuersatz mit Extras (Gebäck mit Belag/Service: 10 %). */
const DEFAULT_RATES_WITH_EXTRAS: Readonly<Record<string, VatRate>> = { kornspitz: 10 }

export function isVatRate(value: unknown): value is VatRate {
  return value === 4.9 || value === 10 || value === 20
}

/** Formatiert einen Steuersatz deutsch, z. B. 4,9 %. */
export function formatVatRate(rate: VatRate): string {
  return `${String(rate).replace('.', ',')} %`
}

function validateExtra(productName: string, extra: ProductExtra): ProductExtra {
  if (typeof extra.id !== 'string' || extra.id.trim() === '') {
    throw new Error(`Extra-ID fehlt für ${productName}`)
  }
  if (typeof extra.name !== 'string' || extra.name.trim() === '') {
    throw new Error(`Extraname fehlt für ${productName}`)
  }
  if (!Number.isSafeInteger(extra.priceCents) || extra.priceCents < 0) {
    throw new RangeError(`Ungültiger Extrapreis für ${productName}`)
  }
  return { id: extra.id, name: extra.name, priceCents: extra.priceCents }
}

export const PRODUCTS: readonly Product[] = products.map(product => {
  const category = PRODUCT_CATEGORIES.find(entry => entry.id === product.categoryId)
  if (!category) throw new Error(`Unbekannte Warengruppe für ${product.name}`)
  if (!isVatRate(product.vatRate)) {
    throw new RangeError(`Ungültiger Steuersatz für ${product.name}`)
  }
  const extras = product.extras.map(extra => validateExtra(product.name, extra))
  if (new Set(extras.map(extra => extra.id)).size !== extras.length) {
    throw new Error(`Doppelte Extra-ID für ${product.name}`)
  }
  return {
    productId: product.productId,
    name: product.name,
    unitPriceCents: product.unitPriceCents,
    categoryId: category.id,
    vatRate: product.vatRate,
    vatRateWithExtras: DEFAULT_RATES_WITH_EXTRAS[product.productId] ?? product.vatRate,
    extras,
  }
})

/** Steuersatz einer Auswahl: mit mindestens einem Extra gilt vatRateWithExtras. */
export function vatRateFor(product: Product, extraCount: number): VatRate {
  return extraCount > 0 ? product.vatRateWithExtras ?? product.vatRate : product.vatRate
}

/** Beschriftung der Kassentaste, bei leerer Beschriftung der Artikelname. */
export function buttonLabelOf(product: Product & { buttonLabel?: string }): string {
  return trimVisibleText(product.buttonLabel ?? '') ?? product.name
}

/** Nur sichtbare und nicht archivierte Produkte erscheinen im Tastenfeld. */
export function isSellable(product: Product & { visible?: boolean, archived?: boolean }): boolean {
  return product.visible !== false && product.archived !== true
}

/** Startsortiment aus der Demovorschau als bearbeitbarer Katalog. */
export function createDefaultCatalog(): Catalog {
  return {
    revision: 0,
    categories: PRODUCT_CATEGORIES.map(category => ({ ...category })),
    products: PRODUCTS.map(product => ({
      ...product,
      extras: product.extras.map(extra => ({ ...extra })),
      vatRateWithExtras: product.vatRateWithExtras ?? product.vatRate,
      buttonLabel: '',
      buttonColor: 'auto',
      buttonArt: 'auto',
      visible: true,
      archived: false,
    })),
  }
}

/** Unabhängige Tiefenkopie eines Katalogs. */
export function cloneCatalog(catalog: Catalog): Catalog {
  return {
    revision: catalog.revision,
    categories: catalog.categories.map(category => ({ id: category.id, label: category.label })),
    products: catalog.products.map(cloneCatalogProduct),
    ...(catalog.bundles?.length && { bundles: catalog.bundles.map(b => ({
      id: b.id, name: b.name, categoryId: b.categoryId, buttonLabel: b.buttonLabel, buttonColor: b.buttonColor,
      buttonArt: b.buttonArt, visible: b.visible, archived: b.archived, priceCents: b.priceCents,
      items: b.items.map(i => ({ productId: i.productId, name: i.name, priceCents: i.priceCents, vatRate: i.vatRate })),
    })) }),
  }
}

export function cloneCatalogProduct(product: CatalogProduct): CatalogProduct {
  return {
    productId: product.productId,
    ...(product.openPrice && { openPrice: true }),
    name: product.name,
    unitPriceCents: product.unitPriceCents,
    categoryId: product.categoryId,
    vatRate: product.vatRate,
    vatRateWithExtras: product.vatRateWithExtras,
    extras: product.extras.map(extra => ({ id: extra.id, name: extra.name, priceCents: extra.priceCents })),
    buttonLabel: product.buttonLabel,
    buttonColor: product.buttonColor,
    buttonArt: buttonArtOf(product),
    visible: product.visible,
    archived: product.archived,
  }
}

/** Verkaufsfähige Produkte in Tastenreihenfolge, nur aus bekannten Warengruppen. */
export function sellableProducts(catalog: Catalog): CatalogProduct[] {
  const known = new Set(catalog.categories.map(category => category.id))
  return catalog.products.filter(product => isSellable(product) && known.has(product.categoryId))
}

export function utf8ByteLength(value: string): number {
  return new TextEncoder().encode(value).length
}

/** Feldfehler mit stabilem Schlüssel, z. B. "product:bosna:name" oder "product:bosna:extra:scharf:price". */
export type CatalogIssue = {
  key: string
  message: string
}

export class CatalogValidationError extends Error {
  readonly issues: CatalogIssue[]

  constructor(issues: CatalogIssue[]) {
    super(issues[0]?.message ?? 'Sortiment ist ungültig.')
    this.name = 'CatalogValidationError'
    this.issues = issues
  }
}

export const issueKey = {
  category: (id: string, field: 'label' | 'id') => `category:${id}:${field}`,
  product: (id: string, field: 'name' | 'price' | 'category' | 'vat' | 'vatWithExtras' | 'buttonLabel' | 'buttonColor' | 'buttonArt' | 'extras' | 'id' | 'flags') =>
    `product:${id}:${field}`,
  extra: (productId: string, extraId: string, field: 'name' | 'price' | 'id') => `product:${productId}:extra:${extraId}:${field}`,
}

const CONTROL = /[\p{Cc}\p{Bidi_Control}]/u

function checkId(value: unknown, label: string): string | null {
  if (typeof value !== 'string' || value.trim() === '') return `${label} fehlt.`
  if (value.trim() !== value || CONTROL.test(value) || utf8ByteLength(value) > MAX_ID_BYTES) {
    return `${label} ist ungültig.`
  }
  return null
}

export function checkName(value: unknown, label: string, controls = CONTROL): string | null {
  if (typeof value !== 'string' || trimVisibleText(value) === null) return `${label} darf nicht leer sein.`
  if (controls.test(value)) return `${label} darf keine Steuerzeichen enthalten.`
  if (utf8ByteLength(value.trim()) > MAX_NAME_BYTES) return `${label} ist zu lang (höchstens ${MAX_NAME_BYTES} Byte).`
  return null
}

export function checkOfferLabel(value: string, controls = CONTROL): string | null {
  if (controls.test(value)) return 'Tastenbeschriftung darf keine Steuerzeichen enthalten.'
  if (utf8ByteLength(value) > MAX_NAME_BYTES) return `Tastenbeschriftung ist zu lang (höchstens ${MAX_NAME_BYTES} Byte).`
  return null
}

export function checkPrice(value: unknown, minimum: 0 | 1, label: string): string | null {
  if (typeof value !== 'number' || !Number.isSafeInteger(value)) return `${label} muss ein Betrag in Euro und Cent sein.`
  if (value < minimum) return minimum === 1 ? `${label} muss größer als 0 € sein.` : `${label} darf nicht negativ sein.`
  if (value > MAX_PRICE_CENTS) return `${label} darf höchstens 1.000.000,00 € betragen.`
  return null
}

/**
 * Prüft einen Katalog vollständig und liefert alle Feldfehler in deutscher
 * Sprache. Ein leeres Ergebnis bedeutet: speicher- und verkaufsfähig.
 */
export function validateCatalog(catalog: Catalog, readingLegacy = false): CatalogIssue[] {
  const controls = readingLegacy ? /\p{Cc}/u : CONTROL
  const issues: CatalogIssue[] = []
  const add = (key: string, message: string | null) => {
    if (message) issues.push({ key, message })
  }

  if (!catalog || typeof catalog !== 'object') return [{ key: 'catalog', message: 'Sortiment fehlt.' }]
  if (!Number.isSafeInteger(catalog.revision) || catalog.revision < 0) {
    add('catalog', 'Sortimentsstand ist ungültig.')
  }
  if (!Array.isArray(catalog.categories) || !Array.isArray(catalog.products)) {
    return [...issues, { key: 'catalog', message: 'Sortiment ist unvollständig.' }]
  }
  if (catalog.categories.length > MAX_CATEGORIES) add('catalog', `Höchstens ${MAX_CATEGORIES} Warengruppen möglich.`)
  if (catalog.products.length > MAX_PRODUCTS) add('catalog', `Höchstens ${MAX_PRODUCTS} Artikel möglich.`)

  const categoryIds = new Set<string>()
  const categoryLabels = new Set<string>()
  for (const category of catalog.categories) {
    const idError = checkId(category.id, 'Warengruppen-ID')
    add(issueKey.category(String(category.id), 'id'), idError)
    if (!idError) {
      if (categoryIds.has(category.id)) add(issueKey.category(category.id, 'id'), 'Warengruppen-ID ist doppelt vergeben.')
      categoryIds.add(category.id)
    }
    const labelError = checkName(category.label, 'Name der Warengruppe', controls)
    add(issueKey.category(String(category.id), 'label'), labelError)
    if (!labelError) {
      const normalized = category.label.trim().toLocaleLowerCase('de-AT')
      if (categoryLabels.has(normalized)) {
        add(issueKey.category(category.id, 'label'), `Warengruppe „${category.label.trim()}“ gibt es bereits.`)
      }
      categoryLabels.add(normalized)
    }
  }

  const productIds = new Set<string>()
  for (const product of catalog.products) {
    const pid = String(product.productId)
    if (product.openPrice && product.extras?.length) add(issueKey.product(pid, 'extras'), 'Freie Artikel erlauben keine Extras.')
    const idError = checkId(product.productId, 'Artikel-ID')
    add(issueKey.product(pid, 'id'), idError)
    if (!idError) {
      if (productIds.has(pid)) add(issueKey.product(pid, 'id'), 'Artikel-ID ist doppelt vergeben.')
      productIds.add(pid)
    }
    add(issueKey.product(pid, 'name'), checkName(product.name, 'Artikelname', controls))
    add(issueKey.product(pid, 'price'), checkPrice(product.unitPriceCents, 1, 'Preis'))
    if (!categoryIds.has(product.categoryId)) add(issueKey.product(pid, 'category'), 'Bitte eine Warengruppe wählen.')
    if (!isVatRate(product.vatRate)) add(issueKey.product(pid, 'vat'), 'Steuersatz muss 4,9 %, 10 % oder 20 % sein.')
    if (!isVatRate(product.vatRateWithExtras)) {
      add(issueKey.product(pid, 'vatWithExtras'), 'Steuersatz mit Extras muss 4,9 %, 10 % oder 20 % sein.')
    }
    if (typeof product.buttonLabel !== 'string') {
      add(issueKey.product(pid, 'buttonLabel'), 'Tastenbeschriftung ist ungültig.')
    } else if (controls.test(product.buttonLabel)) {
      add(issueKey.product(pid, 'buttonLabel'), 'Tastenbeschriftung darf keine Steuerzeichen enthalten.')
    } else if (utf8ByteLength(product.buttonLabel.trim()) > MAX_NAME_BYTES) {
      add(issueKey.product(pid, 'buttonLabel'), `Tastenbeschriftung ist zu lang (höchstens ${MAX_NAME_BYTES} Byte).`)
    }
    if (!BUTTON_COLORS.includes(product.buttonColor)) add(issueKey.product(pid, 'buttonColor'), 'Bitte eine Tastenfarbe wählen.')
    // Fehlend bedeutet 'auto' (ältere Stände). Beim Lesen gespeicherter Stände
    // fällt ein unbekanntes Symbol auf 'auto' zurück, statt die Kasse zu sperren.
    if (product.buttonArt !== undefined && !isButtonArt(product.buttonArt) && !readingLegacy) {
      add(issueKey.product(pid, 'buttonArt'), 'Bitte ein Symbol aus der Galerie wählen.')
    }
    if (typeof product.visible !== 'boolean' || typeof product.archived !== 'boolean') {
      add(issueKey.product(pid, 'flags'), 'Sichtbarkeit ist ungültig.')
    }

    if (!Array.isArray(product.extras)) {
      add(issueKey.product(pid, 'extras'), 'Extras sind ungültig.')
      continue
    }
    if (product.extras.length > MAX_EXTRAS_PER_PRODUCT) {
      add(issueKey.product(pid, 'extras'), `Höchstens ${MAX_EXTRAS_PER_PRODUCT} Extras pro Artikel möglich.`)
    }
    const extraIds = new Set<string>()
    const extraNames = new Set<string>()
    for (const extra of product.extras) {
      const eid = String(extra.id)
      const extraIdError = checkId(extra.id, 'Extra-ID')
      add(issueKey.extra(pid, eid, 'id'), extraIdError)
      if (!extraIdError) {
        if (extraIds.has(eid)) add(issueKey.extra(pid, eid, 'id'), 'Extra-ID ist doppelt vergeben.')
        extraIds.add(eid)
      }
      const nameError = checkName(extra.name, 'Name des Extras', controls)
      add(issueKey.extra(pid, eid, 'name'), nameError)
      if (!nameError) {
        const normalized = extra.name.trim().toLocaleLowerCase('de-AT')
        if (extraNames.has(normalized)) add(issueKey.extra(pid, eid, 'name'), `Extra „${extra.name.trim()}“ gibt es bereits.`)
        extraNames.add(normalized)
      }
      add(issueKey.extra(pid, eid, 'price'), checkPrice(extra.priceCents, 0, 'Aufpreis'))
    }
  }
  for (const bundle of catalog.bundles ?? []) {
    const key = 'bundle:' + bundle.id
    add(key, checkId(bundle.id, 'Aktions-ID'))
    add(key, checkName(bundle.name, 'Aktion', controls))
    add(key, checkPrice(bundle.priceCents, 1, 'Aktionspreis'))
    add(key, checkOfferLabel(bundle.buttonLabel, controls))
    if (productIds.has(bundle.id) || !categoryIds.has(bundle.categoryId) || !BUTTON_COLORS.includes(bundle.buttonColor)
      || !isButtonArt(bundle.buttonArt)) {
      add(key, 'Bitte die Aktionstaste prüfen.')
    }
    productIds.add(bundle.id)
    if (bundle.items.length < 2 || bundle.items.length > 50 || bundle.items.reduce((sum, i) => sum + i.priceCents, 0) !== bundle.priceCents) {
      add(key, 'Zwei bis 50 Komponenten müssen zusammen den Aktionspreis ergeben.')
    }
    for (const i of bundle.items) {
      add(key, checkPrice(i.priceCents, 1, 'Komponentenpreis'))
      const p = catalog.products.find(p => p.productId === i.productId)
      if (!p || !isVatRate(i.vatRate) || (!bundle.archived && (p.archived || p.openPrice || p.name !== i.name || p.vatRate !== i.vatRate))) {
        add(key, 'Komponente in „' + bundle.name + '“ prüfen.')
      }
    }
  }
  return issues
}

/**
 * Liefert eine bereinigte Kopie (Namen und Beschriftungen ohne äußere
 * Leerzeichen) oder wirft CatalogValidationError mit allen Feldfehlern.
 */
export function normalizeCatalog(catalog: Catalog, readingLegacy = false): Catalog {
  // Vorhandene Artikel mit alten Richtungszeichen müssen zur Korrektur
  // erreichbar bleiben. Originalwerte werden für geparkte Positionen benötigt.
  const issues = validateCatalog(catalog, readingLegacy)
  if (issues.length) throw new CatalogValidationError(issues)
  const copy = cloneCatalog(catalog)
  for (const category of copy.categories) category.label = category.label.trim()
  for (const product of copy.products) {
    product.name = product.name.trim()
    product.buttonLabel = trimVisibleText(product.buttonLabel) ?? ''
    for (const extra of product.extras) extra.name = extra.name.trim()
  }
  for (const b of copy.bundles ?? []) {
    b.name = b.name.trim()
    b.buttonLabel = b.buttonLabel.trim()
  }
  return copy
}

/** Wandelt einen Katalogartikel in den Basistyp für Warenkorb und Belege um. */
export function toProduct(product: CatalogProduct): Product {
  return {
    productId: product.productId,
    ...(product.openPrice && { openPrice: true }),
    name: product.name,
    unitPriceCents: product.unitPriceCents,
    categoryId: product.categoryId,
    vatRate: product.vatRate,
    vatRateWithExtras: product.vatRateWithExtras,
    extras: product.extras.map(extra => ({ ...extra })),
  }
}

function randomToken(): string {
  const cryptoApi = globalThis.crypto
  if (cryptoApi?.randomUUID) return cryptoApi.randomUUID().replace(/-/g, '').slice(0, 10)
  return Math.random().toString(36).slice(2, 12).padEnd(10, '0')
}

/** Erzeugt eine neue, nicht vergebene stabile ID wie "artikel-3f9a…". */
export function createUniqueId(prefix: string, existing: Iterable<string>, token: () => string = randomToken): string {
  const taken = new Set(existing)
  for (let attempt = 0; attempt < 100; attempt++) {
    const id = `${prefix}-${token()}`
    if (!taken.has(id)) return id
  }
  throw new Error('Es konnte keine freie ID erzeugt werden.')
}

/** Verschiebt ein Element unveränderlich; Ziel außerhalb des Arrays wird ignoriert. */
export function moveItem<T>(items: readonly T[], from: number, to: number): T[] {
  const next = [...items]
  if (from < 0 || from >= next.length || to < 0 || to >= next.length || from === to) return next
  const [item] = next.splice(from, 1)
  next.splice(to, 0, item as T)
  return next
}

/**
 * Verschiebt einen Artikel innerhalb seiner Warengruppe um eine Position
 * (direction -1 nach vorne, +1 nach hinten). Andere Artikel behalten ihre Plätze.
 */
export function moveProductWithinCategory(
  productsInOrder: readonly CatalogProduct[],
  productId: string,
  direction: -1 | 1,
  includeArchived = false,
): CatalogProduct[] {
  const product = productsInOrder.find(entry => entry.productId === productId)
  if (!product) return [...productsInOrder]
  const peers = productsInOrder
    .map((entry, index) => ({ entry, index }))
    .filter(({ entry }) => entry.categoryId === product.categoryId && (includeArchived || !entry.archived))
  const position = peers.findIndex(({ entry }) => entry.productId === productId)
  const neighbour = peers[position + direction]
  if (position < 0 || !neighbour) return [...productsInOrder]
  const next = [...productsInOrder]
  const own = peers[position]!.index
  next[own] = neighbour.entry
  next[neighbour.index] = product
  return next
}

/** Größte Reste, bei Gleichstand in Komponentenreihenfolge. */
export function splitPrice(cents: number, weights: number[]) {
  const total = weights.reduce((s, w) => s + BigInt(w), 0n)
  if (total <= 0n) return []
  const parts = weights.map((w, index) => {
    const scaled = BigInt(cents) * BigInt(w)
    return { index, cents: Number(scaled / total), remainder: Number(scaled % total) }
  })
  const rest = cents - parts.reduce((s, p) => s + p.cents, 0)
  for (const p of [...parts].sort((a, b) => b.remainder - a.remainder).slice(0, rest)) p.cents++
  return parts.map(p => p.cents)
}
