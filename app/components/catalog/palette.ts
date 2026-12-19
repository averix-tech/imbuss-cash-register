import { AUTO_CATEGORY_COLORS, type ButtonColor } from '../../domain/catalog'

export type ToneName = Exclude<ButtonColor, 'auto'>

export type Tone = {
  tile: string
  border: string
  accent: string
}

/** Farbpalette der Kassentasten: heller Tastengrund, Rand und gut lesbarer Akzent. */
export const TONES: Readonly<Record<ToneName, Tone>> = {
  orange: { tile: '#ffebd4', border: '#f4cba3', accent: '#93420d' },
  blue: { tile: '#dfedff', border: '#b9d5fa', accent: '#1756a4' },
  green: { tile: '#dff4e8', border: '#afdcc7', accent: '#096846' },
  rose: { tile: '#ffe4ea', border: '#f5bccb', accent: '#a11d48' },
  violet: { tile: '#ece7ff', border: '#cfc3f6', accent: '#5733ad' },
  yellow: { tile: '#fff3bf', border: '#ead57a', accent: '#6f5200' },
}

export const COLOR_LABELS: Readonly<Record<ButtonColor, string>> = {
  auto: 'Wie Gruppe',
  orange: 'Orange',
  blue: 'Blau',
  green: 'Grün',
  rose: 'Rosa',
  violet: 'Violett',
  yellow: 'Gelb',
}

/** Farbe der Warengruppe an Position index (wiederholt sich nach sechs Gruppen). */
export function categoryTone(index: number): ToneName {
  const safe = Number.isInteger(index) && index >= 0 ? index : 0
  return AUTO_CATEGORY_COLORS[safe % AUTO_CATEGORY_COLORS.length]!
}

/** Tatsächliche Tastenfarbe: eigene Farbe oder Farbe der Warengruppe. */
export function resolveTone(color: ButtonColor | undefined, categoryIndex: number): ToneName {
  return color && color !== 'auto' && color in TONES ? color : categoryTone(categoryIndex)
}

export function toneStyle(name: ToneName): Record<string, string> {
  const tone = TONES[name]
  return { '--tile': tone.tile, '--border': tone.border, '--accent': tone.accent }
}
