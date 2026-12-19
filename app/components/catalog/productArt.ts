import { PRODUCTS } from '../../domain/catalog'

/** Illustrationen, die ProductArt zeichnen kann. */
export type ArtKey =
  | 'kaesekrainer' | 'bosna' | 'duerum' | 'falafel-duerum' | 'pommes' | 'leberkaes-semmel'
  | 'ayran' | 'mineralwasser' | 'almdudler' | 'cola' | 'apfelsaft-gespritzt' | 'radler'
  | 'kornspitz' | 'apfelstrudel' | 'erdaepfelsalat' | 'kaffee' | 'monogram'

const KNOWN = new Set<ArtKey>([
  'kaesekrainer', 'bosna', 'duerum', 'falafel-duerum', 'pommes', 'leberkaes-semmel',
  'ayran', 'mineralwasser', 'almdudler', 'cola', 'apfelsaft-gespritzt', 'radler',
  'kornspitz', 'apfelstrudel', 'erdaepfelsalat', 'kaffee',
])

/** Stichworte im Artikelnamen → passende Ersatzillustration (erste Übereinstimmung gewinnt). */
const KEYWORDS: readonly [RegExp, ArtKey][] = [
  [/falafel|vegi|vegan/, 'falafel-duerum'],
  [/d[uü]r[uü]m|d[oö]ner|kebab|kebap|wrap|yufka|box|bowl/, 'duerum'],
  [/pommes|fries|wedges|kartoffelspalten/, 'pommes'],
  [/bosna|hot ?dog/, 'bosna'],
  [/krainer|wurst|w[uü]rstel|frankfurter|debreziner|bratwurst|sucuk/, 'kaesekrainer'],
  [/semmel|sandwich|sand\b|burger|toast|leberk[aä]s|schnitzel|weckerl|baguette/, 'leberkaes-semmel'],
  [/kornspitz|brot|brezel|gebäck|geb[aä]ck|weckerl|croissant/, 'kornspitz'],
  [/strudel|kuchen|torte|baklava|krapfen|muffin|dessert|eis\b/, 'apfelstrudel'],
  [/salat|gem[uü]se|hummus/, 'erdaepfelsalat'],
  [/ayran|joghurt|milch|lassi/, 'ayran'],
  [/kaffee|espresso|melange|cappuccino|latte|\btee\b|kakao|verl[aä]ngerter/, 'kaffee'],
  [/bier|radler|m[aä]rzen|pils|weizen|stiegl|g[oö]sser|ottakringer/, 'radler'],
  [/saft|spritzer|gespritzt|nektar|smoothie/, 'apfelsaft-gespritzt'],
  [/cola|pepsi|fanta|sprite|eistee|limo|red ?bull|energy|dose/, 'cola'],
  [/almdudler|kracherl|schartner/, 'almdudler'],
  [/wasser|mineral|r[oö]merquelle|v[oö]slauer|soda/, 'mineralwasser'],
]

/** Ursprüngliche Namen der Demoartikel; nur unter diesem Namen gilt ihre eigene Illustration. */
const ORIGINAL_NAMES = new Map(PRODUCTS.map(product => [product.productId, normalizeName(product.name)]))

function normalizeName(name: string): string {
  return name.trim().replace(/\s+/g, ' ').toLocaleLowerCase('de-AT')
}

function fromKeywords(text: string): ArtKey | null {
  const lower = text.toLocaleLowerCase('de-AT')
  for (const [pattern, key] of KEYWORDS) {
    if (pattern.test(lower)) return key
  }
  return null
}

/**
 * Wählt eine Illustration. Ein Demoartikel behält seine eigene Zeichnung nur,
 * solange er seinen ursprünglichen Namen trägt. Sonst entscheidet ein
 * Stichwort im aktuellen Namen, ohne Treffer ein neutrales Monogramm.
 */
export function resolveArtKey(productId: string, name?: string): ArtKey {
  const known = KNOWN.has(productId as ArtKey) ? productId as ArtKey : null
  if (name === undefined || name.trim() === '') return known ?? fromKeywords(productId) ?? 'monogram'
  if (known && ORIGINAL_NAMES.get(productId) === normalizeName(name)) return known
  return fromKeywords(name) ?? 'monogram'
}

/** Erstes sichtbares Zeichen (Graphem) des Namens in Großschrift für das Monogramm. */
export function monogramOf(name: string): string {
  const trimmed = name.trim()
  if (!trimmed) return '?'
  const Segmenter = (Intl as unknown as { Segmenter?: new (locale: string, options: { granularity: 'grapheme' }) => { segment: (s: string) => Iterable<{ segment: string }> } }).Segmenter
  if (Segmenter) {
    for (const part of new Segmenter('de-AT', { granularity: 'grapheme' }).segment(trimmed)) {
      return part.segment.toLocaleUpperCase('de-AT')
    }
  }
  return Array.from(trimmed)[0]!.toLocaleUpperCase('de-AT')
}
