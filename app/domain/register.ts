import { hasVisibleContent } from './visibleText'
import { PRODUCTS, vatRateFor, type Bundle, type CatalogProduct, type Product, type ProductExtra, type VatRate } from './catalog'

export type { ProductExtra, VatRate } from './catalog'

export type SaleLine = {
  bundleId?: string
  bundleInstance?: string
  bundleName?: string
  lineId: string
  productId: string
  name: string
  unitPriceCents: number
  quantity: number
  extras: ProductExtra[]
  note: string
  vatRate: VatRate
}

export type OrderDraft = {
  lines: SaleLine[]
  note: string
  discountCents: number
}

export type ParkedOrder = OrderDraft & {
  id: string
  name: string
}

export type PaymentMethod = 'cash' | 'card'

export type Payment = {
  foreign?: import('./currency').ForeignCash
  method: PaymentMethod
  amountCents: number
  tenderedCents: number
  tipCents?: number
  confirmed: boolean
}

export type SaleRequest = OrderDraft & {
  employeeId?: string
  requestId: string
  payments: Payment[]
  parkedOrderId?: string
}

export type SaleResult = {
  requestId: string
  saleId: number
  totalCents: number
  changeCents: number
}

export type Checkout = { reserved?: boolean, cardConfirmed?: boolean, request: SaleRequest, result: SaleResult | null, reversedBySaleId?: number | null }

export type VatBreakdown = {
  vatRate: VatRate
  grossCents: number
  netCents: number
  vatCents: number
}

export type OrderLineSummary = {
  lineId: string
  grossCents: number
  discountCents: number
  totalCents: number
}

export type OrderSummary = {
  itemCount: number
  subtotalCents: number
  discountCents: number
  totalCents: number
  lineSummaries: OrderLineSummary[]
  vatGroups: VatBreakdown[]
}

export type PaymentSummary = {
  totalCents: number
  paidCents: number
  cashCents: number
  cardCents: number
  changeCents: number
}

export type AddProductOptions = {
  extras?: readonly ProductExtra[]
  note?: string
  lineId?: string
}

export const MAX_QUANTITY = 1_000_000
export const MAX_NOTE_LENGTH = 500
export const MAX_ID_LENGTH = 200
export const MAX_ORDER_NAME_LENGTH = 100

const MAX_SAFE = BigInt(Number.MAX_SAFE_INTEGER)

const euroFormatter = new Intl.NumberFormat('de-AT', {
  style: 'currency',
  currency: 'EUR',
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})
let fallbackIdCounter = 0

function toSafeNumber(value: bigint, message: string): number {
  if (value > MAX_SAFE || value < -MAX_SAFE) {
    throw new RangeError(message)
  }
  return Number(value)
}

function assertPrice(priceCents: number): void {
  if (!Number.isSafeInteger(priceCents) || priceCents <= 0) {
    throw new RangeError('Preis muss ein positiver ganzzahliger Cent-Betrag sein.')
  }
}

function assertExtraPrice(priceCents: number): void {
  if (!Number.isSafeInteger(priceCents) || priceCents < 0) {
    throw new RangeError('Extrapreis muss ein nichtnegativer ganzzahliger Cent-Betrag sein.')
  }
}

function assertQuantity(quantity: number, allowZero = false): void {
  if (!Number.isSafeInteger(quantity)) {
    throw new RangeError('Menge muss eine ganze Zahl sein.')
  }
  if (quantity > MAX_QUANTITY) {
    throw new RangeError(`Menge darf höchstens ${MAX_QUANTITY} betragen.`)
  }
  if (quantity < 0) {
    throw new RangeError('Menge darf nicht negativ sein.')
  }
  if (quantity === 0 && !allowZero) {
    throw new RangeError('Menge muss eine ganze Zahl größer als 0 sein.')
  }
}

function assertVatRate(vatRate: number): asserts vatRate is VatRate {
  if (vatRate !== 4.9 && vatRate !== 10 && vatRate !== 20) {
    throw new RangeError('Steuersatz muss 4,9, 10 oder 20 Prozent betragen.')
  }
}

function assertText(value: unknown, message: string): asserts value is string {
  if (typeof value !== 'string' || value.trim() === '') {
    throw new Error(message)
  }
}

function assertId(value: unknown, message: string): asserts value is string {
  assertText(value, message)
  if (value.length > MAX_ID_LENGTH) {
    throw new RangeError(`${message.replace(/fehlt\.?$/, '')} darf höchstens ${MAX_ID_LENGTH} Zeichen lang sein.`)
  }
}

function assertNote(note: unknown, label = 'Notiz'): asserts note is string {
  if (typeof note !== 'string') {
    throw new Error(`${label} muss Text sein.`)
  }
  if (Array.from(note).some(c => /\p{Cc}/u.test(c) && !'\r\n\t'.includes(c))) {
    throw new Error(`${label} enthält ungültige Zeichen.`)
  }
  if (note.length > MAX_NOTE_LENGTH) {
    throw new RangeError(`${label} darf höchstens ${MAX_NOTE_LENGTH} Zeichen lang sein.`)
  }
}

function assertExtra(extra: ProductExtra): void {
  if (!extra || typeof extra !== 'object') {
    throw new Error('Extra fehlt.')
  }
  assertText(extra.id, 'Extra-ID fehlt.')
  assertText(extra.name, 'Extraname fehlt.')
  assertExtraPrice(extra.priceCents)
}

function assertExtras(extras: readonly ProductExtra[]): void {
  if (!Array.isArray(extras)) {
    throw new Error('Extras müssen eine Liste sein.')
  }
  const seen = new Set<string>()
  for (const extra of extras) {
    assertExtra(extra)
    if (seen.has(extra.id)) {
      throw new Error(`Extra "${extra.name}" ist mehrfach ausgewählt.`)
    }
    seen.add(extra.id)
  }
}

function assertLine(line: SaleLine, allowLegacy = false): void {
  if (!line || typeof line !== 'object') {
    throw new Error('Bestellungsposition fehlt.')
  }
  const raw = line as Partial<SaleLine>
  if (raw.lineId === undefined) {
    if (!allowLegacy) throw new Error('Positions-ID fehlt.')
  } else {
    assertText(raw.lineId, 'Positions-ID fehlt.')
  }
  assertText(raw.productId, 'Artikel-ID fehlt.')
  assertText(raw.name, 'Artikelname fehlt.')
  assertPrice(raw.unitPriceCents as number)
  assertQuantity(raw.quantity as number)
  if (raw.extras === undefined) {
    if (!allowLegacy) throw new Error('Extras müssen eine Liste sein.')
  } else {
    assertExtras(raw.extras)
  }
  if (raw.note === undefined) {
    if (!allowLegacy) assertNote(raw.note, 'Positionsnotiz')
  } else {
    assertNote(raw.note, 'Positionsnotiz')
  }
  if (raw.vatRate === undefined) {
    if (!allowLegacy) assertVatRate(raw.vatRate as unknown as number)
  } else {
    assertVatRate(raw.vatRate)
  }
}

function lineGrossBig(line: SaleLine): bigint {
  let unit = BigInt(line.unitPriceCents)
  const extras = Array.isArray(line.extras) ? line.extras : []
  for (const extra of extras) {
    unit += BigInt(extra.priceCents)
  }
  return unit * BigInt(line.quantity)
}

function cloneExtra(extra: ProductExtra): ProductExtra {
  return { id: extra.id, name: extra.name, priceCents: extra.priceCents }
}

function cloneLine(line: SaleLine): SaleLine {
  return {
    lineId: line.lineId,
    ...(line.bundleId && { bundleId: line.bundleId, bundleInstance: line.bundleInstance, bundleName: line.bundleName }),
    productId: line.productId,
    name: line.name,
    unitPriceCents: line.unitPriceCents,
    quantity: line.quantity,
    note: line.note,
    vatRate: line.vatRate,
    extras: (Array.isArray(line.extras) ? line.extras : []).map(cloneExtra),
  }
}

function deepFreezeExtra(extra: ProductExtra): ProductExtra {
  return Object.freeze(cloneExtra(extra))
}

function deepFreezeLine(line: SaleLine): SaleLine {
  const extras = Object.freeze(line.extras.map(deepFreezeExtra)) as ProductExtra[]
  return Object.freeze({
    lineId: line.lineId,
    ...(line.bundleId && { bundleId: line.bundleId, bundleInstance: line.bundleInstance, bundleName: line.bundleName }),
    productId: line.productId,
    name: line.name,
    unitPriceCents: line.unitPriceCents,
    quantity: line.quantity,
    extras,
    note: line.note,
    vatRate: line.vatRate,
  })
}

function normalizeLegacyLine(line: SaleLine): SaleLine {
  const raw = line as Partial<SaleLine>
  if (
    raw.lineId !== undefined
    && raw.extras !== undefined
    && raw.note !== undefined
    && raw.vatRate !== undefined
  ) {
    return line
  }
  assertText(raw.productId, 'Artikel-ID fehlt.')
  assertText(raw.name, 'Artikelname fehlt.')
  assertPrice(raw.unitPriceCents as number)
  assertQuantity(raw.quantity as number)
  let vatRate = raw.vatRate
  if (vatRate === undefined) {
    const catalogProduct = PRODUCTS.find(product => product.productId === raw.productId)
    if (!catalogProduct) {
      throw new Error(`Steuersatz für Artikel "${raw.name}" fehlt.`)
    }
    vatRate = catalogProduct.vatRate
  }
  return {
    lineId: raw.lineId ?? raw.productId!,
    productId: raw.productId!,
    name: raw.name!,
    unitPriceCents: raw.unitPriceCents as number,
    quantity: raw.quantity as number,
    extras: raw.extras ?? [],
    note: raw.note ?? '',
    vatRate,
  }
}

function validateProduct(product: Product): void {
  assertText(product.productId, 'Artikel-ID fehlt.')
  assertText(product.name, 'Artikelname fehlt.')
  assertPrice(product.unitPriceCents)
  assertVatRate(product.vatRate)
  if (product.vatRateWithExtras !== undefined) assertVatRate(product.vatRateWithExtras)
  assertExtras(product.extras)
}

function resolveProductExtras(
  product: Product,
  selected: readonly ProductExtra[],
): ProductExtra[] {
  if (!Array.isArray(selected)) {
    throw new Error('Extras müssen eine Liste sein.')
  }
  const seen = new Set<string>()
  const resolved: ProductExtra[] = []
  for (const extra of selected) {
    assertExtra(extra)
    if (seen.has(extra.id)) {
      throw new Error(`Extra "${extra.name}" ist mehrfach ausgewählt.`)
    }
    const catalogExtra = product.extras.find(entry => entry.id === extra.id)
    if (
      !catalogExtra
      || catalogExtra.name !== extra.name
      || catalogExtra.priceCents !== extra.priceCents
    ) {
      throw new Error(`Extra "${extra.name}" passt nicht zum Artikel "${product.name}".`)
    }
    seen.add(extra.id)
    resolved.push(cloneExtra(catalogExtra))
  }
  return resolved
}

function validateDiscountCents(subtotalCents: number, discountCents: number): void {
  if (!Number.isSafeInteger(subtotalCents) || subtotalCents < 0) {
    throw new RangeError('Bestellwert muss ein nichtnegativer ganzzahliger Cent-Betrag sein.')
  }
  if (!Number.isSafeInteger(discountCents) || discountCents < 0) {
    throw new RangeError('Rabatt muss ein nichtnegativer ganzzahliger Cent-Betrag sein.')
  }
  if (discountCents === 0 && subtotalCents === 0) return
  if (discountCents >= subtotalCents) {
    throw new RangeError('Rabatt muss kleiner als der Bestellwert sein.')
  }
}

/** Formatiert einen Cent-Betrag österreichisch, z. B. 450 als "€ 4,50". */
export function formatEuro(cents: number): string {
  if (!Number.isSafeInteger(cents)) {
    throw new RangeError('Betrag muss ein ganzzahliger Cent-Wert sein.')
  }
  const amount = BigInt(Math.abs(cents))
  const euros = Number(amount / 100n)
  const fraction = String(amount % 100n).padStart(2, '0')
  // Nur ganze Euro an Intl übergeben. Auch bei -0,01 bleibt das Vorzeichen erhalten.
  return euroFormatter.formatToParts(cents < 0 ? -euros : euros)
    .map(part => part.type === 'fraction' ? fraction : part.value)
    .join('')
}

/**
 * Fügt ein Produkt hinzu. Ein unveränderter Artikel mit derselben
 * Grundposition wird zusammengefasst; Extras oder Notizen erzeugen eigene
 * Positionen mit eigener lineId.
 */
export function rateForSelection(product: Product, extras: readonly ProductExtra[]): VatRate {
  return vatRateFor(product, extras.length)
}

/** Wie catalog::matches_product. Die Beschriftung der Taste ist kein Verkaufsmerkmal. */
export function matchesProduct(line: SaleLine, product?: CatalogProduct): boolean {
  return !!product && !product.archived && product.productId === line.productId
    && (product.openPrice ? !line.extras.length : product.name === line.name && product.unitPriceCents === line.unitPriceCents)
    && rateForSelection(product, line.extras) === line.vatRate
    && line.extras.every(item => product.extras.some(extra =>
      extra.id === item.id && extra.name === item.name && extra.priceCents === item.priceCents,
    ))
}

export function addProduct(
  lines: readonly SaleLine[],
  product: Product,
  options: AddProductOptions = {},
): SaleLine[] {
  validateProduct(product)
  const note = options.note ?? ''
  assertNote(note, 'Positionsnotiz')
  const extras = resolveProductExtras(product, options.extras ?? [])

  const nextLines = lines.map(cloneLine)
  const isPlain = extras.length === 0 && note === ''

  if (options.lineId !== undefined) {
    assertText(options.lineId, 'Positions-ID fehlt.')
    if (nextLines.some(line => line.lineId === options.lineId)) {
      throw new Error(`Positions-ID "${options.lineId}" ist bereits vergeben.`)
    }
  }

  if (isPlain && options.lineId === undefined) {
    const existingIndex = nextLines.findIndex(line =>
      !line.bundleInstance && line.productId === product.productId
      && line.name === product.name
      && line.unitPriceCents === product.unitPriceCents
      && line.vatRate === product.vatRate
      && line.note === ''
      && line.extras.length === 0,
    )
    if (existingIndex >= 0) {
      const existing = nextLines[existingIndex]!
      assertQuantity(existing.quantity)
      const nextQuantity = existing.quantity + 1
      assertQuantity(nextQuantity)
      nextLines[existingIndex] = { ...existing, quantity: nextQuantity }
      return nextLines
    }
  }

  let lineId: string
  if (options.lineId !== undefined) {
    lineId = options.lineId
  } else if (isPlain && !nextLines.some(line => line.lineId === product.productId)) {
    lineId = product.productId
  } else {
    do {
      lineId = createRequestId()
    } while (nextLines.some(line => line.lineId === lineId))
  }

  nextLines.push({
    lineId,
    productId: product.productId,
    name: product.name,
    unitPriceCents: product.unitPriceCents,
    quantity: 1,
    extras,
    note,
    vatRate: rateForSelection(product, extras),
  })
  return nextLines
}

/** Setzt die Menge einer Position anhand ihrer lineId. Menge 0 entfernt die Position. */
export function setLineQuantity(
  lines: readonly SaleLine[],
  lineId: string,
  quantity: number,
): SaleLine[] {
  assertQuantity(quantity, true)
  if (quantity === 0) {
    return removeLine(lines, lineId)
  }
  const instance = lines.find(line => line.lineId === lineId)?.bundleInstance
  return lines.map(line =>
    line.lineId === lineId || (instance && line.bundleInstance === instance) ? { ...cloneLine(line), quantity } : cloneLine(line),
  )
}

/** Erhöht oder verringert die Menge einer Position anhand ihrer lineId um delta. */
export function incrementLine(
  lines: readonly SaleLine[],
  lineId: string,
  delta = 1,
): SaleLine[] {
  if (!Number.isSafeInteger(delta)) {
    throw new RangeError('Mengenänderung muss eine ganze Zahl sein.')
  }
  const line = lines.find(item => item.lineId === lineId)
  if (!line) {
    return lines.map(cloneLine)
  }
  assertQuantity(line.quantity)
  return setLineQuantity(lines, lineId, line.quantity + delta)
}

/** Entfernt eine Position anhand ihrer lineId vollständig aus der Bestellung. */
export function removeLine(lines: readonly SaleLine[], lineId: string): SaleLine[] {
  const instance = lines.find(line => line.lineId === lineId)?.bundleInstance
  return lines
    .filter(line => line.lineId !== lineId && (!instance || instance !== line.bundleInstance))
    .map(cloneLine)
}

/** Summiert eine Position inklusive Extras mal Menge in ganzzahligen Cent. */
export function calculateLineTotalCents(line: SaleLine): number {
  assertLine(line)
  return toSafeNumber(lineGrossBig(line), 'Positionsbetrag ist zu groß.')
}

/** Summiert alle Positionen inklusive Extras mal Menge ausschließlich in ganzzahligen Cent. */
export function calculateTotalCents(lines: readonly SaleLine[]): number {
  if (!Array.isArray(lines)) {
    throw new Error('Bestellpositionen fehlen.')
  }
  let total = 0n
  for (const line of lines) {
    assertLine(line, true)
    total += lineGrossBig(line)
    if (total > MAX_SAFE) {
      throw new RangeError('Gesamtbetrag ist zu groß.')
    }
  }
  return Number(total)
}

/** Zählt alle einzelnen Artikel in der Bestellung. */
export function countItems(lines: readonly SaleLine[]): number {
  return lines.reduce((sum, line) => sum + line.quantity, 0)
}

/**
 * Berechnet einen prozentualen Rabatt kaufmännisch gerundet auf ganze Cent.
 * Die Angabe ist ein ganzzahliger Prozentsatz von 0 bis 99.
 */
export function calculatePercentageDiscount(grossCents: number, percent: number): number {
  if (!Number.isSafeInteger(grossCents) || grossCents <= 0) {
    throw new RangeError('Bestellwert muss ein positiver ganzzahliger Cent-Betrag sein.')
  }
  if (!Number.isSafeInteger(percent) || percent < 0 || percent >= 100) {
    throw new RangeError('Rabattprozent muss eine ganze Zahl von 0 bis 99 sein.')
  }
  const discount = (BigInt(grossCents) * BigInt(percent) + 50n) / 100n
  const result = toSafeNumber(discount, 'Rabattbetrag ist zu groß.')
  validateDiscountCents(grossCents, result)
  return result
}

/** Prüft einen festen Rabatt in Cent und gibt ihn unverändert zurück. */
export function calculateFixedDiscount(grossCents: number, discountCents: number): number {
  validateDiscountCents(grossCents, discountCents)
  return discountCents
}

/**
 * Erstellt eine geprüfte, unveränderliche Bestellübersicht mit Rabattverteilung
 * auf Positionen und enthaltener Umsatzsteuer je Steuersatz.
 */
export function calculateOrderSummary(draft: OrderDraft): OrderSummary {
  if (!draft || typeof draft !== 'object') {
    throw new Error('Bestellentwurf fehlt.')
  }
  if (!Array.isArray(draft.lines)) {
    throw new Error('Bestellpositionen fehlen.')
  }
  assertNote(draft.note, 'Bestellnotiz')

  if (draft.lines.length > 500) throw new RangeError('Höchstens 500 Positionen pro Bestellung.')
  const seenLineIds = new Set<string>()
  const lineGross: bigint[] = []
  let subtotal = 0n
  let itemCount = 0n

  for (const line of draft.lines) {
    assertLine(line)
    if (seenLineIds.has(line.lineId)) {
      throw new Error(`Position "${line.name}" ist mehrfach in der Bestellung.`)
    }
    seenLineIds.add(line.lineId)
    const gross = lineGrossBig(line)
    if (gross > MAX_SAFE) {
      throw new RangeError('Positionsbetrag ist zu groß.')
    }
    subtotal += gross
    if (subtotal > MAX_SAFE) {
      throw new RangeError('Gesamtbetrag ist zu groß.')
    }
    itemCount += BigInt(line.quantity)
    if (itemCount > MAX_SAFE) {
      throw new RangeError('Artikelanzahl ist zu groß.')
    }
    lineGross.push(gross)
  }

  const subtotalCents = Number(subtotal)
  validateDiscountCents(subtotalCents, draft.discountCents)

  if (draft.lines.length === 0) {
    return {
      itemCount: 0,
      subtotalCents: 0,
      discountCents: 0,
      totalCents: 0,
      lineSummaries: [],
      vatGroups: [],
    }
  }

  const discountBig = BigInt(draft.discountCents)
  const allocations = lineGross.map(() => 0n)

  if (discountBig > 0n) {
    const shares = lineGross.map((gross, index) => {
      const numerator = gross * discountBig
      return {
        index,
        floor: numerator / subtotal,
        remainder: numerator % subtotal,
      }
    })
    let allocated = 0n
    for (const share of shares) {
      allocations[share.index] = share.floor
      allocated += share.floor
    }
    const leftoverBig = discountBig - allocated
    if (leftoverBig < 0n || leftoverBig > BigInt(shares.length)) {
      throw new Error('Rabattverteilung konnte nicht berechnet werden.')
    }
    const byRemainder = [...shares].sort((left, right) => {
      if (left.remainder > right.remainder) return -1
      if (left.remainder < right.remainder) return 1
      return left.index - right.index
    })
    const leftover = Number(leftoverBig)
    for (let i = 0; i < leftover; i += 1) {
      const target = byRemainder[i]
      if (!target) throw new Error('Rabattverteilung konnte nicht berechnet werden.')
      allocations[target.index] = (allocations[target.index] ?? 0n) + 1n
    }
  }

  const lineSummaries: OrderLineSummary[] = []
  const groups = new Map<VatRate, bigint>()
  let discountedTotal = 0n

  for (let index = 0; index < draft.lines.length; index += 1) {
    const line = draft.lines[index]!
    const gross = lineGross[index]!
    const discount = allocations[index]!
    const discountedGross = gross - discount
    discountedTotal += discountedGross
    groups.set(line.vatRate, (groups.get(line.vatRate) ?? 0n) + discountedGross)
    lineSummaries.push({
      lineId: line.lineId,
      grossCents: toSafeNumber(gross, 'Positionsbetrag ist zu groß.'),
      discountCents: toSafeNumber(discount, 'Rabattbetrag ist zu groß.'),
      totalCents: toSafeNumber(discountedGross, 'Positionsbetrag ist zu groß.'),
    })
  }

  const vatGroups: VatBreakdown[] = []
  for (const vatRate of [4.9, 10, 20] as const) {
    const gross = groups.get(vatRate)
    if (gross === undefined) continue
    const rate = vatRate === 4.9 ? 49n : BigInt(vatRate) * 10n
    const denominator = 1000n + rate
    const numerator = gross * rate
    const vat = (2n * numerator + denominator) / (2n * denominator)
    const net = gross - vat
    vatGroups.push({
      vatRate,
      grossCents: toSafeNumber(gross, 'Bruttobetrag ist zu groß.'),
      netCents: toSafeNumber(net, 'Nettobetrag ist zu groß.'),
      vatCents: toSafeNumber(vat, 'Steuerbetrag ist zu groß.'),
    })
  }

  const totalCents = toSafeNumber(discountedTotal, 'Gesamtbetrag ist zu groß.')
  if (totalCents !== subtotalCents - draft.discountCents) {
    throw new Error('Rabattverteilung konnte nicht berechnet werden.')
  }

  return {
    itemCount: toSafeNumber(itemCount, 'Artikelanzahl ist zu groß.'),
    subtotalCents,
    discountCents: draft.discountCents,
    totalCents,
    lineSummaries,
    vatGroups,
  }
}

/** Erstellt einen geprüften, tief kopierten Bestellentwurf. */
export function createOrderDraft(
  lines: readonly SaleLine[],
  note = '',
  discountCents = 0,
): OrderDraft {
  if (!Array.isArray(lines)) {
    throw new Error('Bestellpositionen fehlen.')
  }
  const draft: OrderDraft = {
    lines: lines.map(line => {
      assertLine(line)
      return cloneLine(line)
    }),
    note,
    discountCents,
  }
  calculateOrderSummary(draft)
  return draft
}

/** Erstellt eine geprüfte, tief kopierte geparkte Bestellung. */
export function createParkedOrder(
  draft: OrderDraft,
  id: string,
  name: string,
): ParkedOrder {
  assertId(id, 'Bestell-ID fehlt.')
  if (!hasVisibleContent(name)) throw new Error('Name der geparkten Bestellung fehlt.')
  if (name.length > MAX_ORDER_NAME_LENGTH) {
    throw new RangeError(`Name der geparkten Bestellung darf höchstens ${MAX_ORDER_NAME_LENGTH} Zeichen lang sein.`)
  }
  const snapshot = createOrderDraft(draft.lines, draft.note, draft.discountCents)
  return {
    id,
    name,
    lines: snapshot.lines,
    note: snapshot.note,
    discountCents: snapshot.discountCents,
  }
}

/**
 * Prüft Zahlungen gegen die Gesamtsumme: exakte Deckung, höchstens ein Bar-
 * und ein Kartenanteil, Wechselgeld nur bar sowie bestätigte Kartenzahlung.
 */
export function validatePayments(
  payments: readonly Payment[],
  totalCents: number,
): PaymentSummary {
  if (!Number.isSafeInteger(totalCents) || totalCents <= 0) {
    throw new RangeError('Gesamtbetrag muss ein positiver ganzzahliger Cent-Betrag sein.')
  }
  if (!Array.isArray(payments) || payments.length === 0) {
    throw new Error('Keine Zahlung angegeben.')
  }

  const seenMethods = new Set<PaymentMethod>()
  let cashCents = 0
  let cardCents = 0
  let changeCents = 0
  let paid = 0n

  for (const payment of payments) {
    if (!payment || typeof payment !== 'object') {
      throw new Error('Zahlung fehlt.')
    }
    if (payment.method !== 'cash' && payment.method !== 'card') {
      throw new Error('Zahlungsart muss Bar oder Karte sein.')
    }
    if (seenMethods.has(payment.method)) {
      throw new Error(
        payment.method === 'cash'
          ? 'Höchstens ein Baranteil erlaubt.'
          : 'Höchstens ein Kartenanteil erlaubt.',
      )
    }
    seenMethods.add(payment.method)
    if (!Number.isSafeInteger(payment.amountCents) || payment.amountCents <= 0) {
      throw new RangeError('Zahlungsbetrag muss ein positiver ganzzahliger Cent-Betrag sein.')
    }
    if (!Number.isSafeInteger(payment.tenderedCents) || payment.tenderedCents < 0) {
      throw new RangeError('Gegebener Betrag muss ein nichtnegativer ganzzahliger Cent-Betrag sein.')
    }
    const tip = payment.tipCents ?? 0
    if (!Number.isSafeInteger(tip) || tip < 0 || (tip > 0
      && (payment.method !== 'cash' || tip > payment.tenderedCents - payment.amountCents))) {
      throw new RangeError('Bartrinkgeld darf das Rückgeld nicht übersteigen.')
    }
    if (typeof payment.confirmed !== 'boolean') {
      throw new Error('Bestätigung der Zahlung fehlt.')
    }

    if (payment.method === 'card') {
      if (!payment.confirmed) {
        throw new Error('Kartenzahlung muss bestätigt werden.')
      }
      if (payment.tenderedCents !== payment.amountCents) {
        throw new RangeError('Bei Kartenzahlung muss der gegebene Betrag dem Anteil entsprechen.')
      }
      cardCents += payment.amountCents
    } else {
      if (payment.tenderedCents < payment.amountCents) {
        throw new RangeError('Bar gegeben muss mindestens dem Baranteil entsprechen.')
      }
      if (!payment.confirmed) throw new Error('Baranteil muss bestätigt werden.')
      cashCents += payment.amountCents
      changeCents += payment.tenderedCents - payment.amountCents - tip
    }
    paid += BigInt(payment.amountCents)
  }

  if (paid !== BigInt(totalCents)) {
    throw new RangeError('Zahlungen müssen die Gesamtsumme exakt decken.')
  }

  return {
    totalCents,
    paidCents: Number(paid),
    cashCents,
    cardCents,
    changeCents,
  }
}

/**
 * Erstellt einen unveränderlichen Verkaufs-Snapshot aus Entwurf, Zahlungen und
 * optionaler Referenz auf eine geparkte Bestellung.
 */
export function createSaleRequest(
  lines: readonly SaleLine[],
  requestId: string,
): SaleRequest
export function createSaleRequest(
  draft: OrderDraft,
  requestId: string,
  payments: readonly Payment[],
  parkedOrderId?: string,
  employeeId?: string,
): SaleRequest
export function createSaleRequest(
  draftOrLines: OrderDraft | readonly SaleLine[],
  requestId: string,
  payments?: readonly Payment[],
  parkedOrderId?: string,
  employeeId?: string,
): SaleRequest {
  assertId(requestId, 'Buchungs-ID fehlt.')

  let draft: OrderDraft
  let effectivePayments: readonly Payment[]
  if (Array.isArray(draftOrLines)) {
    // Kompatibilität mit der bisherigen Bar-Kassenoberfläche: Sie übergibt
    // Positionen ohne explizite Zahlung; diese werden als bestätigte Barzahlung
    // ohne Wechselgeld abgebildet. Alte Positionen ohne neue Felder werden aus
    // dem Demokatalog ergänzt.
    draft = {
      lines: (draftOrLines as readonly SaleLine[]).map(normalizeLegacyLine),
      note: '',
      discountCents: 0,
    }
    if (draft.lines.length === 0) {
      throw new Error('Die Bestellung ist leer.')
    }
    if (payments === undefined) {
      const total = calculateTotalCents(draft.lines)
      effectivePayments = [{
        method: 'cash',
        amountCents: total,
        tenderedCents: total,
        confirmed: true,
      }]
    } else {
      effectivePayments = payments
    }
  } else {
    draft = draftOrLines as OrderDraft
    if (!draft || typeof draft !== 'object') {
      throw new Error('Bestellentwurf fehlt.')
    }
    if (!Array.isArray(draft.lines)) {
      throw new Error('Bestellpositionen fehlen.')
    }
    if (draft.lines.length === 0) {
      throw new Error('Die Bestellung ist leer.')
    }
    if (payments === undefined) {
      throw new Error('Zahlungsangaben fehlen.')
    }
    effectivePayments = payments
  }

  const summary = calculateOrderSummary(draft)
  validatePayments(effectivePayments, summary.totalCents)

  if (parkedOrderId !== undefined) {
    assertId(parkedOrderId, 'Bestell-ID für geparkte Bestellung fehlt.')
  }

  const snapshotLines = Object.freeze(draft.lines.map(deepFreezeLine)) as SaleLine[]
  const snapshotPayments = Object.freeze(
    effectivePayments.map(payment => Object.freeze({
      method: payment.method,
      amountCents: payment.amountCents,
      tenderedCents: payment.tenderedCents,
      ...(payment.foreign && { foreign: Object.freeze({ currency: payment.foreign.currency, units: payment.foreign.units, rate: payment.foreign.rate }) }),
      ...(payment.tipCents ? { tipCents: payment.tipCents } : {}),
      confirmed: payment.confirmed,
    })),
  ) as Payment[]

  const request: SaleRequest = {
    requestId,
    lines: snapshotLines,
    note: draft.note,
    discountCents: draft.discountCents,
    payments: snapshotPayments,
    ...(parkedOrderId === undefined ? {} : { parkedOrderId }),
    ...(employeeId ? { employeeId } : {}),
  }
  return Object.freeze(request)
}

/** Erstellt ein unveränderliches Verkaufsergebnis passend zu einem Snapshot. */
export function createSaleResult(request: SaleRequest, saleId: number): SaleResult {
  if (!Number.isSafeInteger(saleId) || saleId <= 0) {
    throw new RangeError('Verkaufsnummer muss eine positive ganze Zahl sein.')
  }
  const summary = calculateOrderSummary(request)
  const paymentSummary = validatePayments(request.payments, summary.totalCents)
  return Object.freeze({
    requestId: request.requestId,
    saleId,
    totalCents: summary.totalCents,
    changeCents: paymentSummary.changeCents,
  })
}

/** Erzeugt eine eindeutige Buchungs-ID für einen neuen Verkaufsvorgang. */
export function createRequestId(): string {
  const cryptoApi = globalThis.crypto
  if (cryptoApi && typeof cryptoApi.randomUUID === 'function') {
    return cryptoApi.randomUUID()
  }
  fallbackIdCounter += 1
  return `sale-${Date.now().toString(36)}-${fallbackIdCounter.toString(36)}-${Math.random()
    .toString(36)
    .slice(2, 10)}`
}

/**
 * Liefert die bestehende ID einer fehlgeschlagenen Buchung für einen erneuten
 * Versuch oder erzeugt eine neue ID für einen neuen Verkauf.
 */
export function nextRequestId(
  activeRequestId: string | null,
  generate: () => string = createRequestId,
): string {
  if (typeof activeRequestId === 'string' && activeRequestId.trim() !== '') {
    return activeRequestId
  }
  return generate()
}

export function addBundle(lines: readonly SaleLine[], b: Bundle): SaleLine[] {
  const bundleInstance = createRequestId()
  return [...lines, ...b.items.map(i => ({
    lineId: createRequestId(), productId: i.productId, name: i.name, quantity: 1,
    unitPriceCents: i.priceCents, vatRate: i.vatRate, extras: [], note: '',
    bundleInstance, bundleId: b.id, bundleName: b.name,
  }))]
}

export function matchesBundle(lines: readonly SaleLine[], bundles: readonly Bundle[] | undefined, line: SaleLine) {
  const bundle = bundles?.find(b => b.id === line.bundleId && !b.archived)
  const group = lines.filter(l => l.bundleInstance === line.bundleInstance)
  return bundle && bundle.name === line.bundleName && bundle.items.length === group.length && bundle.items.every((i, index) => {
    const part = group[index]!
    return i.productId === part.productId && i.name === part.name && i.priceCents === part.unitPriceCents && i.vatRate === part.vatRate
  })
}
