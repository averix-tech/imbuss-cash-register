/**
 * Parst eine Euro-Eingabe mit Komma oder Punkt in ganzzahlige Cent.
 * Nur äußere Leerzeichen werden entfernt; sämtliche Binnenleerzeichen
 * (auch geschützte Leerzeichen) und Steuer-/Formatzeichen werden abgelehnt.
 */
export function parseEuroToCents(input: string): number | null {
  if (typeof input !== 'string') return null
  const trimmed = input.trim()
  if (trimmed === '') return null
  if (/[\p{White_Space}\p{Z}\p{Cc}\p{Cf}]/u.test(trimmed)) return null

  let normalized = trimmed.replace(',', '.')
  if (normalized === '.') return null
  if (normalized.startsWith('.')) normalized = `0${normalized}`
  if (!/^\d+(?:\.\d{0,2})?$/.test(normalized)) return null
  const [euroPart = '0', fractionPart = ''] = normalized.split('.')
  const fraction = fractionPart.padEnd(2, '0')
  const cents = BigInt(euroPart) * 100n + BigInt(fraction === '' ? '0' : fraction)
  if (cents > BigInt(Number.MAX_SAFE_INTEGER)) return null
  return Number(cents)
}

/** Formatiert ganze Cent als Euro-Eingabewert mit Komma, z. B. 450 als "4,50". */
export function centsToEuroInput(cents: number): string {
  if (!Number.isSafeInteger(cents) || cents < 0) {
    throw new RangeError('Betrag muss ein nichtnegativer ganzzahliger Cent-Betrag sein.')
  }
  const amount = BigInt(cents)
  const euros = amount / 100n
  const fraction = String(amount % 100n).padStart(2, '0')
  return `${euros},${fraction}`
}
