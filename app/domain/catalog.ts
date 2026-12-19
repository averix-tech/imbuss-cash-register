import products from './products.json'

export type CategoryId = 'speisen' | 'getraenke' | 'snacks'

/** Österreichischer Umsatzsteuersatz in Prozent. */
export type VatRate = 4.9 | 10 | 20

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
  productId: string
  name: string
  unitPriceCents: number
  categoryId: CategoryId
  vatRate: VatRate
  extras: ProductExtra[]
}

export const PRODUCT_CATEGORIES: readonly ProductCategory[] = [
  { id: 'speisen', label: 'Speisen' },
  { id: 'getraenke', label: 'Getränke' },
  { id: 'snacks', label: 'Snacks & Süßes' },
]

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
  if (product.vatRate !== 4.9 && product.vatRate !== 10 && product.vatRate !== 20) {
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
    extras,
  }
})
