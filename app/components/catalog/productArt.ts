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
  [/kaffee|espresso|melange|cappuccino|latte|tee\b|kakao|verl[aä]ngerter/, 'kaffee'],
  [/bier|radler|m[aä]rzen|pils|weizen|stiegl|g[oö]sser|ottakringer/, 'radler'],
  [/saft|spritzer|gespritzt|nektar|smoothie/, 'apfelsaft-gespritzt'],
  [/cola|pepsi|fanta|sprite|eistee|limo|red ?bull|energy|dose/, 'cola'],
  [/almdudler|kracherl|schartner/, 'almdudler'],
  [/wasser|mineral|r[oö]merquelle|v[oö]slauer|soda/, 'mineralwasser'],
]

/** Wählt eine Illustration: bekannte Artikel-ID, sonst Stichwort im Namen, sonst Monogramm. */
export function resolveArtKey(productId: string, name = ''): ArtKey {
  if (KNOWN.has(productId as ArtKey)) return productId as ArtKey
  const text = `${name} ${productId}`.toLocaleLowerCase('de-AT')
  for (const [pattern, key] of KEYWORDS) {
    if (pattern.test(text)) return key
  }
  return 'monogram'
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
