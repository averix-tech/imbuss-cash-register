import { describe, expect, it } from 'vitest'
import { centsToEuroInput, parseEuroToCents } from '../app/components/register/euro'

describe('parseEuroToCents', () => {
  it.each([
    ['15', 1500],
    ['4,50', 450],
    ['4.5', 450],
    [',5', 50],
    ['0,05', 5],
    ['  12,00  ', 1200],
    ['\t7\n', 700],
    ['1000', 100000],
  ])('akzeptiert %j', (input, cents) => {
    expect(parseEuroToCents(input)).toBe(cents)
  })

  it.each([
    '1 5',
    '1 0',
    '1 2,0 0',
    '12, 00',
    '1 000',
    '1 000',
    '1 000',
    '1\t5',
    '1​5',
    '1﻿5',
    '1‍5',
    '1.000,00',
    '1,000.00',
    '',
    '   ',
    ',',
    '.',
    '0,005',
    '-1',
    '+1',
    '1e2',
    'abc',
    '1,2,3',
    '99999999999999999999',
  ])('lehnt %j ab', (input) => {
    expect(parseEuroToCents(input)).toBeNull()
  })

  it('lehnt Nicht-Strings ab', () => {
    expect(parseEuroToCents(15 as unknown as string)).toBeNull()
  })
})

describe('centsToEuroInput', () => {
  it('formatiert Cent als Komma-Eingabe und prüft den Bereich', () => {
    expect(centsToEuroInput(0)).toBe('0,00')
    expect(centsToEuroInput(608)).toBe('6,08')
    expect(parseEuroToCents(centsToEuroInput(123456))).toBe(123456)
    expect(() => centsToEuroInput(-1)).toThrow(RangeError)
    expect(() => centsToEuroInput(1.5)).toThrow(RangeError)
  })
})
