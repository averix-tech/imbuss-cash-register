import type { Product } from './catalog'

export type SaleLine = {
  productId: string
  name: string
  unitPriceCents: number
  quantity: number
}

export type SaleRequest = {
  requestId: string
  lines: SaleLine[]
}

export type SaleResult = {
  saleId: number
  totalCents: number
}

export type Checkout = { request: SaleRequest, result: SaleResult | null }

export const MAX_QUANTITY = 1_000_000

const euroFormatter = new Intl.NumberFormat('de-AT', {
  style: 'currency',
  currency: 'EUR',
  minimumFractionDigits: 2,
  maximumFractionDigits: 2,
})
let fallbackIdCounter = 0

function assertPrice(priceCents: number): void {
  if (!Number.isSafeInteger(priceCents) || priceCents <= 0) {
    throw new RangeError('Preis muss ein positiver ganzzahliger Cent-Betrag sein.')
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

function assertLine(line: SaleLine): void {
  if (typeof line.productId !== 'string' || line.productId.trim() === '') {
    throw new Error('Artikel-ID fehlt.')
  }
  if (typeof line.name !== 'string' || line.name.trim() === '') {
    throw new Error('Artikelname fehlt.')
  }
  assertPrice(line.unitPriceCents)
  assertQuantity(line.quantity)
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

/** Fügt ein Produkt hinzu oder erhöht die Menge einer bestehenden Position. */
export function addProduct(lines: readonly SaleLine[], product: Product): SaleLine[] {
  if (typeof product.productId !== 'string' || product.productId.trim() === '') {
    throw new Error('Artikel-ID fehlt.')
  }
  if (typeof product.name !== 'string' || product.name.trim() === '') {
    throw new Error('Artikelname fehlt.')
  }
  assertPrice(product.unitPriceCents)

  const existing = lines.find(line => line.productId === product.productId)
  if (existing) {
    assertQuantity(existing.quantity)
    const nextQuantity = existing.quantity + 1
    assertQuantity(nextQuantity)
    return lines.map(line =>
      line.productId === product.productId
        ? { ...line, quantity: nextQuantity }
        : { ...line },
    )
  }

  return [
    ...lines.map(line => ({ ...line })),
    {
      productId: product.productId,
      name: product.name,
      unitPriceCents: product.unitPriceCents,
      quantity: 1,
    },
  ]
}

/** Setzt die Menge einer Position. Menge 0 entfernt die Position. */
export function setLineQuantity(
  lines: readonly SaleLine[],
  productId: string,
  quantity: number,
): SaleLine[] {
  assertQuantity(quantity, true)
  if (quantity === 0) {
    return removeLine(lines, productId)
  }
  return lines.map(line =>
    line.productId === productId ? { ...line, quantity } : { ...line },
  )
}

/** Erhöht oder verringert die Menge einer Position um delta. */
export function incrementLine(
  lines: readonly SaleLine[],
  productId: string,
  delta = 1,
): SaleLine[] {
  if (!Number.isSafeInteger(delta)) {
    throw new RangeError('Mengenänderung muss eine ganze Zahl sein.')
  }
  const line = lines.find(item => item.productId === productId)
  if (!line) {
    return lines.map(item => ({ ...item }))
  }
  assertQuantity(line.quantity)
  return setLineQuantity(lines, productId, line.quantity + delta)
}

/** Entfernt eine Position vollständig aus der Bestellung. */
export function removeLine(lines: readonly SaleLine[], productId: string): SaleLine[] {
  return lines
    .filter(line => line.productId !== productId)
    .map(line => ({ ...line }))
}

/** Summiert alle Positionen ausschließlich in ganzzahligen Cent. */
export function calculateTotalCents(lines: readonly SaleLine[]): number {
  let total = 0
  for (const line of lines) {
    assertLine(line)
    const lineTotal = line.unitPriceCents * line.quantity
    if (!Number.isSafeInteger(lineTotal)) {
      throw new RangeError('Positionsbetrag ist zu groß.')
    }
    total += lineTotal
    if (!Number.isSafeInteger(total)) {
      throw new RangeError('Gesamtbetrag ist zu groß.')
    }
  }
  return total
}

/** Zählt alle einzelnen Artikel in der Bestellung. */
export function countItems(lines: readonly SaleLine[]): number {
  return lines.reduce((sum, line) => sum + line.quantity, 0)
}

/**
 * Erstellt eine unveränderliche Verkaufsanfrage.
 * Eine leere Bestellung oder ungültige Werte werden abgelehnt.
 */
export function createSaleRequest(lines: readonly SaleLine[], requestId: string): SaleRequest {
  if (typeof requestId !== 'string' || requestId.trim() === '') {
    throw new Error('Buchungs-ID fehlt.')
  }
  if (lines.length === 0) {
    throw new Error('Die Bestellung ist leer.')
  }

  const seen = new Set<string>()
  const snapshot: SaleLine[] = lines.map(line => {
    assertLine(line)
    if (seen.has(line.productId)) {
      throw new Error(`Artikel "${line.name}" ist mehrfach in der Bestellung.`)
    }
    seen.add(line.productId)
    return { ...line }
  })

  calculateTotalCents(snapshot)

  return { requestId, lines: snapshot }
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
