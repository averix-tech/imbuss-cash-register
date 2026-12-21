export type Currency = { code: string, name: string, rate: number, active: boolean }
export type ForeignCash = { currency: string, units: number, rate: number }
export type Holdings = Record<string, { units: number, euroCents: number, countedUnits?: number | null }>

export function parseRate(input: string): number | null {
  if (!/^\d{1,12}([,.]\d{0,4})?$/.test(input)) return null
  const [whole, fraction = ''] = input.replace(',', '.').split('.')
  const rate = Number(whole + fraction.padEnd(4, '0'))
  return rate > 0 && Number.isSafeInteger(rate) ? rate : null
}

export function rateText(value: number) {
  return Math.floor(value / 10000) + ',' + String(value % 10000).padStart(4, '0')
}

export function convertedCents(units: number, rate: number) {
  if (!Number.isSafeInteger(units) || units < 0 || !Number.isSafeInteger(rate) || rate <= 0) return null
  const cents = Number(BigInt(units) * BigInt(rate) / 10000n)
  return Number.isSafeInteger(cents) ? cents : null
}

export function foreignText(value: ForeignCash) {
  const units = Math.floor(value.units / 100) + ',' + String(value.units % 100).padStart(2, '0')
  return units + ' ' + value.currency + ' · Kurs ' + rateText(value.rate) + ' EUR'
}
