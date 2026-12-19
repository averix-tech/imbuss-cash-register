import products from './products.json'

export type CategoryId = 'speisen' | 'getraenke' | 'snacks'

export type ProductCategory = {
  id: CategoryId
  label: string
}

export type Product = {
  productId: string
  name: string
  unitPriceCents: number
  categoryId: CategoryId
}

export const PRODUCT_CATEGORIES: readonly ProductCategory[] = [
  { id: 'speisen', label: 'Speisen' },
  { id: 'getraenke', label: 'Getränke' },
  { id: 'snacks', label: 'Snacks & Süßes' },
]

export const PRODUCTS: readonly Product[] = products.map(product => {
  const category = PRODUCT_CATEGORIES.find(entry => entry.id === product.categoryId)
  if (!category) throw new Error(`Unbekannte Warengruppe für ${product.name}`)
  return { ...product, categoryId: category.id }
})
