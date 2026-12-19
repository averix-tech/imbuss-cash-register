import { describe, expect, it } from 'vitest'
import { hasVisibleContent, trimVisibleText } from '../app/domain/visibleText'

describe('hasVisibleContent', () => {
  it.each([
    ['leer', ''],
    ['Leerzeichen', '   '],
    ['Tab und Zeilenumbruch', '\t\n\r'],
    ['geschütztes Leerzeichen', '  '],
    ['Nullbreite-Leerzeichen', '​'],
    ['BOM', '﻿'],
    ['ZWJ und ZWNJ', '‍‌'],
    ['Wortverbinder', '⁠'],
    ['Steuerzeichen', '\u0000\u0007\u007f'],
    ['Richtungszeichen', '‎‏‮'],
    ['alleinstehende kombinierende Zeichen', '́̈'],
    ['Mischung', ' ​ ﻿́ '],
  ])('lehnt %s ab', (_label, value) => {
    expect(hasVisibleContent(value)).toBe(false)
    expect(trimVisibleText(value)).toBeNull()
  })

  it.each([
    'Tisch 3',
    'Abholung Müller',
    'Straße',
    'Jörg & Söhne',
    'Ä',
    '1',
    'Kunde hat storniert – falsches Getränk',
    'é',
  ])('erhält normalen Text %s', (value) => {
    expect(hasVisibleContent(value)).toBe(true)
    expect(trimVisibleText(`  ${value}  `)).toBe(value)
  })

  it('erhält Binnenleerzeichen und lehnt Nicht-Strings ab', () => {
    expect(trimVisibleText('  Tisch  3 ')).toBe('Tisch  3')
    expect(hasVisibleContent(undefined as unknown as string)).toBe(false)
    expect(trimVisibleText(null as unknown as string)).toBeNull()
  })
})
