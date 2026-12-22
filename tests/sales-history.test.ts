// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import SalesHistory from '../app/components/register/SalesHistory.vue'
import type { Payment, SaleLine } from '../app/domain/register'
import { historyEntries } from '../app/components/register/history'
import type { SaleHistoryEntry, SaleRecord } from '../app/components/register/types'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ')
}

const lines: SaleLine[] = [
  {
    lineId: 'k-1',
    productId: 'kaesekrainer',
    name: 'Käsekrainer',
    unitPriceCents: 450,
    quantity: 2,
    extras: [{ id: 'extra-kase', name: 'Extra Käse', priceCents: 100 }],
    note: 'Scharf',
    vatRate: 10,
  },
  {
    lineId: 'd-1',
    productId: 'duerum',
    name: 'Dürüm',
    unitPriceCents: 650,
    quantity: 1,
    extras: [{ id: 'extra-fleisch', name: 'Extra Fleisch', priceCents: 200 }],
    note: '',
    vatRate: 10,
  },
  {
    lineId: 'c-1',
    productId: 'cola',
    name: 'Cola',
    unitPriceCents: 290,
    quantity: 3,
    extras: [],
    note: '',
    vatRate: 20,
  },
]

const payments: Payment[] = [
  { method: 'cash', amountCents: 1000, tenderedCents: 2000, confirmed: true },
  { method: 'card', amountCents: 1770, tenderedCents: 1770, confirmed: true },
]

function makeSale(overrides: Partial<SaleHistoryEntry> = {}): SaleHistoryEntry {
  return {
    saleId: 7,
    timestamp: '19.12.2026 12:30',
    lines,
    note: 'Abholung',
    discountCents: 100,
    payments,
    totalCents: 2770,
    changeCents: 1000,
    reversed: false,
    ...overrides,
  }
}

it('zeigt abgeschlossene Verkäufe mit Positionen, Extras, Notizen und Zahlungsdetails', () => {
  const reversed = makeSale({
    saleId: 8,
    lines: [],
    note: '',
    discountCents: 0,
    payments: [{ method: 'cash', amountCents: 450, tenderedCents: 450, confirmed: true }],
    totalCents: 450,
    reversed: true,
    reversalReason: 'Kunde hat storniert',
  })
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale(), reversed] },
  })

  expect(wrapper.get('[role="dialog"]').attributes('aria-modal')).toBe('true')
  expect(wrapper.text()).toContain('Verkaufsverlauf')
  const active = wrapper.get('[data-sale-id="7"]')
  const activeText = normalize(active.text())
  expect(activeText).toContain('Verkauf Nr. 7')
  expect(activeText).toContain('2× Käsekrainer')
  expect(activeText).toContain('€ 11,00')
  expect(activeText).toContain('Extra Käse (€ 1,00)')
  expect(activeText).toContain('Notiz: Scharf')
  expect(activeText).toContain('Bestellnotiz: Abholung')
  expect(activeText).toContain('Rabatt: - € 1,00')
  expect(activeText).toContain('Bar: € 10,00')
  expect(activeText).toContain('gegeben € 20,00')
  expect(activeText).toContain('Rückgeld € 10,00')
  expect(activeText).toContain('Karte: € 17,70')
  expect(activeText).toContain('am Terminal bestätigt')
  expect(activeText).toContain('€ 27,70')

  const reversedCard = wrapper.get('[data-sale-id="8"]')
  expect(reversedCard.text()).toContain('Storniert')
  expect(reversedCard.text()).toContain('Kunde hat storniert')
  expect(reversedCard.find('.storno-button').exists()).toBe(false)
})

it('bricht eine Storno-Bestätigung ohne Grund oder über Abbrechen folgenlos ab', async () => {
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()] },
  })

  await wrapper.get('[aria-label="Verkauf Nr. 7 stornieren"]').trigger('click')
  const dialog = wrapper.get('[role="alertdialog"]')
  expect(dialog.text()).toContain('Verkauf Nr. 7 stornieren?')
  expect(dialog.text()).toContain('Pflichtfeld')
  const confirm = wrapper.get('.confirm-storno')
  expect(confirm.attributes('disabled')).toBeDefined()

  for (const invisible of ['   ', '\u200b', '\ufeff', '\u200d', '\u00a0', '\u0007', '\u0301', ' \u200b\n\ufeff ']) {
    await wrapper.get('#storno-reason').setValue(invisible)
    expect(confirm.attributes('disabled')).toBeDefined()
    await confirm.trigger('click')
  }
  expect(wrapper.emitted('reverse')).toBeUndefined()

  await wrapper.get('#storno-reason').setValue('Falsche Bestellung')
  expect(confirm.attributes('disabled')).toBeUndefined()
  await wrapper.get('.cancel-storno').trigger('click')
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)
  expect(wrapper.emitted('reverse')).toBeUndefined()

  await wrapper.get('[aria-label="Verkauf Nr. 7 stornieren"]').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(wrapper.find('[role="alertdialog"]').exists()).toBe(false)
  expect(wrapper.emitted('reverse')).toBeUndefined()
})

it('bestätigt Storno nur einmal mit Pflichtgrund und lässt den Originalverkauf bestehen', async () => {
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()] },
  })

  await wrapper.get('[aria-label="Verkauf Nr. 7 stornieren"]').trigger('click')
  await wrapper.get('#storno-reason').setValue('  Kunde storniert  ')
  const confirm = wrapper.get('.confirm-storno')
  await confirm.trigger('click')

  expect(wrapper.emitted('reverse')).toEqual([[{ saleId: 7, reason: 'Kunde storniert' }]])
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('reverse')).toHaveLength(1)

  const activeText = normalize(wrapper.get('[data-sale-id="7"]').text())
  expect(activeText).toContain('Verkauf Nr. 7')
  expect(activeText).toContain('Bar: € 10,00')
  expect(activeText).toContain('Karte: € 17,70')
})

it('deaktiviert Storno während des Speicherns und zeigt Fehler sowie leeren Verlauf', async () => {
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()], busy: true, error: 'Datenbank gesperrt.' },
  })

  expect(wrapper.get('.storno-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('.secondary-button').attributes('disabled')).toBeDefined()
  expect(wrapper.get('[role="alert"]').text()).toContain('Datenbank gesperrt.')
  await wrapper.get('.secondary-button').trigger('click')
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.setProps({ sales: [], busy: false, error: '' })
  expect(wrapper.text()).toContain('Noch keine abgeschlossenen Verkäufe')
  await wrapper.get('.secondary-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toHaveLength(2)
})

it('zeigt im Stornodialog die tatsächlichen Bar- und Kartenanteile aus amountCents', async () => {
  const split = makeSale({
    saleId: 11,
    totalCents: 450,
    payments: [
      { method: 'card', amountCents: 150, tenderedCents: 150, confirmed: true },
      { method: 'cash', amountCents: 300, tenderedCents: 1000, confirmed: true },
    ],
  })
  const wrapper = mount(SalesHistory, { props: { sales: [split] } })

  await wrapper.get('[aria-label="Verkauf Nr. 11 stornieren"]').trigger('click')
  const dialog = wrapper.get('.storno-card')
  expect(normalize(dialog.get('.storno-share--cash').text())).toContain('€ 3,00')
  expect(normalize(dialog.get('.storno-share--card').text())).toContain('€ 1,50')
  expect(normalize(dialog.get('.storno-share--total').text())).toContain('€ 4,50')
  expect(normalize(dialog.text())).not.toContain('€ 10,00')
  const warning = normalize(dialog.get('.storno-card-warning').text())
  expect(warning).toContain('Gegenbuchung allein bestätigt keine Terminalerstattung')
  expect(warning).toContain('€ 1,50')
})

it('zeigt bei reiner Barzahlung keinen Kartenhinweis und Karte mit 0 €', async () => {
  const cash = makeSale({
    saleId: 12,
    totalCents: 608,
    payments: [{ method: 'cash', amountCents: 608, tenderedCents: 1500, confirmed: true }],
  })
  const wrapper = mount(SalesHistory, { props: { sales: [cash] } })
  await wrapper.get('.storno-button').trigger('click')
  expect(normalize(wrapper.get('.storno-share--cash').text())).toContain('€ 6,08')
  expect(normalize(wrapper.get('.storno-share--card').text())).toContain('€ 0,00')
  expect(wrapper.find('.storno-card-warning').exists()).toBe(false)
})

function reversedSale(confirmed: boolean): SaleHistoryEntry {
  return makeSale({
    saleId: 20,
    totalCents: 450,
    payments: [
      { method: 'card', amountCents: 150, tenderedCents: 150, confirmed: true },
      { method: 'cash', amountCents: 300, tenderedCents: 300, confirmed: true },
    ],
    reversed: true,
    reversalReason: 'Falsches Getränk',
    reversal: {
      saleId: 21,
      createdAt: '2026-07-01T10:15:00Z',
      totalCents: -450,
      reason: 'Falsches Getränk',
      cardRefundCents: 150,
      cardRefundConfirmed: confirmed,
    },
  })
}

it('zeigt offene Kartenerstattungen und bestätigt sie erst nach ausdrücklicher Terminalprüfung', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [reversedSale(false)] } })
  const card = wrapper.get('[data-sale-id="20"]')
  const cardText = normalize(card.text())
  expect(cardText).toContain('Storno Nr. 21')
  expect(cardText).toContain('01.07.2026')
  expect(cardText).toContain('12:15')
  expect(normalize(card.get('.refund-state--open').text())).toContain('Kartenerstattung offen: € 1,50')

  await card.get('.refund-button').trigger('click')
  const dialog = wrapper.get('.refund-card')
  expect(dialog.attributes('role')).toBe('alertdialog')
  expect(normalize(dialog.text())).toContain('€ 1,50')
  expect(dialog.text()).toContain('zuerst am Kartenterminal')
  const confirm = wrapper.get('.confirm-refund')
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('confirmRefund')).toBeUndefined()

  await wrapper.get('.refund-check input').setValue(true)
  expect(confirm.attributes('disabled')).toBeUndefined()
  await confirm.trigger('click')
  expect(wrapper.emitted('confirmRefund')).toEqual([[21]])
  await confirm.trigger('click')
  expect(wrapper.emitted('confirmRefund')).toHaveLength(1)

  await wrapper.setProps({ busy: true })
  await wrapper.setProps({ busy: false, sales: [reversedSale(true)] })
  expect(wrapper.find('.refund-card').exists()).toBe(false)
  const done = wrapper.get('[data-sale-id="20"]')
  expect(normalize(done.get('.refund-state--done').text())).toContain('Kartenerstattung erledigt: € 1,50')
  expect(done.find('.refund-button').exists()).toBe(false)
})

it('bricht die Erstattungsbestätigung folgenlos ab und erlaubt nach Fehler einen neuen Versuch', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [reversedSale(false)] } })
  await wrapper.get('.refund-button').trigger('click')
  await wrapper.get('.cancel-refund').trigger('click')
  expect(wrapper.find('.refund-card').exists()).toBe(false)

  await wrapper.get('.refund-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(wrapper.find('.refund-card').exists()).toBe(false)
  expect(wrapper.emitted('confirmRefund')).toBeUndefined()
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.get('.refund-button').trigger('click')
  await wrapper.get('.refund-check input').setValue(true)
  await wrapper.get('.confirm-refund').trigger('click')
  await wrapper.setProps({ error: 'Terminalbestätigung nicht gespeichert.' })
  expect(wrapper.get('.refund-card [role="alert"]').text()).toContain('nicht gespeichert')
  await wrapper.get('.confirm-refund').trigger('click')
  expect(wrapper.emitted('confirmRefund')).toEqual([[21], [21]])
})

it('blättert nur bei vorhandenen Seiten und nicht während des Speicherns', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [makeSale()] } })
  expect(wrapper.find('.pager').exists()).toBe(false)

  await wrapper.setProps({ hasMore: true, hasPrevious: false })
  expect(wrapper.get('.pager-previous').attributes('disabled')).toBeDefined()
  await wrapper.get('.pager-previous').trigger('click')
  await wrapper.get('.pager-next').trigger('click')
  expect(wrapper.emitted('nextPage')).toHaveLength(1)
  expect(wrapper.emitted('previousPage')).toBeUndefined()

  await wrapper.setProps({ hasMore: false, hasPrevious: true })
  await wrapper.get('.pager-previous').trigger('click')
  await wrapper.get('.pager-next').trigger('click')
  expect(wrapper.emitted('previousPage')).toHaveLength(1)
  expect(wrapper.emitted('nextPage')).toHaveLength(1)

  await wrapper.setProps({ busy: true, hasMore: true })
  await wrapper.get('.pager-next').trigger('click')
  await wrapper.get('.pager-previous').trigger('click')
  expect(wrapper.emitted('nextPage')).toHaveLength(1)
  expect(wrapper.emitted('previousPage')).toHaveLength(1)
})

function record(overrides: Partial<SaleRecord>): SaleRecord {
  return {
    saleId: 1,
    createdAt: '2026-12-19T11:30:00Z',
    lines: [],
    payments: [],
    totalCents: 0,
    isReversal: false,
    isReversed: false,
    reversalReason: null,
    reversedBySaleId: null,
    ...overrides,
  }
}

it('löst eingebettete Gegenbuchungen seitenunabhängig auf und formatiert in Europe/Vienna', () => {
  const entries = historyEntries([
    record({
      saleId: 5,
      createdAt: '2026-12-19T11:30:00Z',
      totalCents: 450,
      payments: [
        { method: 'card', amountCents: 150, tenderedCents: 150, confirmed: true },
        { method: 'cash', amountCents: 300, tenderedCents: 500, confirmed: true },
      ],
      isReversed: true,
      reversalReason: 'Falsche Bestellung',
      reversedBySaleId: 99,
      reversal: {
        saleId: 99,
        createdAt: '2026-07-01T22:30:00Z',
        totalCents: -450,
        reason: 'Falsche Bestellung',
        cardRefundCents: 150,
        cardRefundConfirmed: false,
      },
    }),
    record({ saleId: 6, createdAt: '2026-12-19T23:30:00Z', totalCents: 290 }),
  ])

  expect(entries.map(entry => entry.saleId)).toEqual([6, 5])
  expect(normalize(entries[0].timestamp ?? '')).toContain('20.12.2026')
  expect(entries[0].timestamp).toContain('00:30')
  expect(entries[0].reversal).toBeNull()
  const reversed = entries[1]
  expect(reversed.reversed).toBe(true)
  expect(reversed.timestamp).toContain('12:30')
  expect(reversed.reversalReason).toBe('Falsche Bestellung')
  expect(reversed.reversal).toEqual({
    saleId: 99,
    createdAt: '2026-07-01T22:30:00Z',
    totalCents: -450,
    reason: 'Falsche Bestellung',
    cardRefundCents: 150,
    cardRefundConfirmed: false,
  })
})

it('blendet Gegenbuchungsdatensätze aus und nutzt sie ersatzweise ohne eingebettete Daten', () => {
  const entries = historyEntries([
    record({
      saleId: 3,
      totalCents: 500,
      payments: [{ method: 'card', amountCents: 500, tenderedCents: 500, confirmed: true }],
      isReversed: true,
      reversedBySaleId: 4,
    }),
    record({
      saleId: 4,
      createdAt: '2026-12-19T12:00:00Z',
      totalCents: -500,
      isReversal: true,
      reversalOfSaleId: 3,
      reversalReason: 'Doppelt gebucht',
    }),
  ])
  expect(entries).toHaveLength(1)
  expect(entries[0].reversal).toMatchObject({
    saleId: 4,
    reason: 'Doppelt gebucht',
    cardRefundCents: 500,
    cardRefundConfirmed: false,
  })
})

it('isoliert historische Extranamen und stellt den Aufpreis getrennt von links nach rechts dar', () => {
  const item = { ...lines[0]!, name: 'Spezial\u202e', extras: [{ id: 'eid', name: 'Soße\u202e', priceCents: 123 }] }
  const screen = mount(SalesHistory, { props: { sales: [makeSale({ lines: [item] })] } })
  expect(screen.get('.sale-line-row bdi').text()).toBe('Spezial')
  expect(screen.get('.sale-line-detail bdi').text()).toBe('Soße')
  expect(normalize(screen.get('.sale-line-detail bdi[dir="ltr"]').text())).toBe('(€ 1,23)')
  expect(item.extras[0]!.name).toBe('Soße\u202e')
})

it('löst die Suche explizit mit Nummer und Datum aus und setzt sie zurück', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [makeSale()] } })

  await wrapper.get('.search-number').setValue(' 42 ')
  await wrapper.get('.search-date').setValue('2026-12-19')
  expect(wrapper.emitted('search')).toBeUndefined()
  await wrapper.get('form.history-search').trigger('submit')
  expect(wrapper.emitted('search')).toEqual([[{ number: '42', date: '2026-12-19' }]])

  await wrapper.setProps({ searchNumber: '42', searchDate: '2026-12-19', sales: [] })
  expect(wrapper.text()).toContain('Keine Verkäufe für diese Suche gefunden.')
  expect(wrapper.get('.search-active').text()).toContain('Beleg-Nr. 42')
  expect(wrapper.get('.search-active').text()).toContain('19.12.2026')

  await wrapper.get('.search-reset').trigger('click')
  expect(wrapper.emitted('search')?.[1]).toEqual([{ number: '', date: '' }])
  expect((wrapper.get('.search-number').element as HTMLInputElement).value).toBe('')
})

it('übernimmt Suchwerte aus Props und sucht nur nach Datum', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [], searchDate: '2026-12-18' } })
  expect((wrapper.get('.search-date').element as HTMLInputElement).value).toBe('2026-12-18')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('search')?.at(-1)).toEqual([{ number: '', date: '2026-12-18' }])
})

it('weist ungültige Suchwerte ab, ohne zu suchen', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [makeSale()] } })
  for (const value of ['abc', '-3', '0', '1.5', 'V-', 'X-4', 'V-0', 'S-4a', 'VS-4']) {
    await wrapper.get('.search-number').setValue(value)
    await wrapper.get('form').trigger('submit')
    expect(wrapper.get('.search-error').text()).toContain('positive Zahl')
  }
  expect(wrapper.emitted('search')).toBeUndefined()

  await wrapper.get('.search-number').setValue('Nr. 7')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('search')).toEqual([[{ number: '7', date: '' }]])
})

it('fordert Kopie, Küchenbon und Stornobeleg an, ohne zu buchen', async () => {
  const reversed = makeSale({
    saleId: 8,
    reversed: true,
    reversalReason: 'Falsch gebucht',
    reversal: {
      saleId: 9,
      createdAt: '2026-12-19T11:40:00.000Z',
      totalCents: -2770,
      reason: 'Falsch gebucht',
      cardRefundCents: 1770,
      cardRefundConfirmed: true,
    },
  })
  const wrapper = mount(SalesHistory, { props: { sales: [makeSale(), reversed] } })

  expect(wrapper.get('[data-sale-id="7"]').find('.receipt-reversal-button').exists()).toBe(false)
  await wrapper.get('[aria-label="Kopie von Beleg Nr. 7 anzeigen"]').trigger('click')
  await wrapper.get('[aria-label="Küchenbon-Nachdruck zu Verkauf Nr. 7 anzeigen"]').trigger('click')
  await wrapper.get('[aria-label="Kopie von Stornobeleg Nr. 9 anzeigen"]').trigger('click')
  await wrapper.get('[aria-label="Kopie von Beleg Nr. 8 anzeigen"]').trigger('click')

  expect(wrapper.emitted('receipt')).toEqual([
    [{ saleId: 7, mode: 'copy' }],
    [{ saleId: 7, mode: 'kitchen-copy' }],
    [{ saleId: 9, mode: 'copy' }],
    [{ saleId: 8, mode: 'copy' }],
  ])
  expect(wrapper.emitted('reverse')).toBeUndefined()
  expect(wrapper.emitted('confirmRefund')).toBeUndefined()
  expect(wrapper.emitted('close')).toBeUndefined()

  await wrapper.setProps({ busy: true })
  await wrapper.get('[aria-label="Kopie von Beleg Nr. 7 anzeigen"]').trigger('click')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('receipt')).toHaveLength(4)
  expect(wrapper.emitted('search')).toBeUndefined()
})

it('akzeptiert die Referenzen V- und S- aus Tagesbericht und CSV als Belegnummer', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [makeSale()] } })
  const cases: Array<[string, string]> = [
    ['V-1', '1'],
    [' s-4 ', '4'],
    ['S - 13', '13'],
    ['v-42', '42'],
    ['Nr.7', '7'],
    ['8', '8'],
  ]
  for (const [input] of cases) {
    await wrapper.get('.search-number').setValue(input)
    await wrapper.get('form').trigger('submit')
    expect(wrapper.find('.search-error').exists()).toBe(false)
  }
  expect(wrapper.emitted('search')).toEqual(cases.map(([, number]) => [{ number, date: '' }]))
  // Das Eingabefeld zeigt danach die normalisierte Nummer der bestehenden Suche.
  expect((wrapper.get('.search-number').element as HTMLInputElement).value).toBe('8')

  await wrapper.get('.search-number').setValue('S-4')
  await wrapper.get('.search-date').setValue('2026-12-19')
  await wrapper.get('form').trigger('submit')
  expect(wrapper.emitted('search')?.at(-1)).toEqual([{ number: '4', date: '2026-12-19' }])
  // Keine Zifferntastatur erzwingen, damit V- und S- eingegeben werden können.
  expect(wrapper.get('.search-number').attributes('inputmode')).toBeUndefined()
})

it('fordert Küchenbons aus dem Verlauf immer als gekennzeichneten Nachdruck an', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [makeSale()] } })
  const button = wrapper.get('.receipt-kitchen-button')
  expect(button.attributes('aria-label')).toBe('Küchenbon-Nachdruck zu Verkauf Nr. 7 anzeigen')
  await button.trigger('click')
  expect(wrapper.emitted('receipt')).toEqual([[{ saleId: 7, mode: 'kitchen-copy' }]])
})

it('unterscheidet nach Inbetriebnahme Belegnummer und Vorgang und sperrt Demostornos', async () => {
  const sale = makeSale({ saleId: 2, fiscal: {
    receiptId: '7', registerId: 'K-1', kind: 'sale', issuedAt: '2026-01-01T10:00:00Z', qrPayload: 'test', signatureFailed: false,
  } })
  const wrapper = mount(SalesHistory, { props: { commissioned: true, sales: [sale, makeSale()] } })
  expect(wrapper.get('[data-sale-id="2"] h3').text()).toContain('Beleg Nr. 7 · Vorgang V-2')
  const demo = wrapper.get('[data-sale-id="7"]')
  expect(demo.text()).toContain('Demoverkauf')
  expect(demo.get('.storno-button').attributes('disabled')).toBeDefined()
  for (const number of ['7', 'V-7', 'S-7']) {
    await wrapper.get('.search-number').setValue(number)
    await wrapper.get('form').trigger('submit')
    expect(wrapper.emitted('search')?.at(-1)).toEqual([{ number, date: '' }])
  }
  await wrapper.setProps({ closed: true })
  expect(wrapper.get('[data-sale-id="2"] .storno-button').attributes('disabled')).toBeDefined()
})

it('sucht nach Betrag und Uhrzeit mit dem heutigen Wiener Datum', async () => {
  const wrapper = mount(SalesHistory, { props: { sales: [] } })
  await wrapper.get('.search-amount').setValue('12,34')
  await wrapper.get('.search-from').setValue('14:30')
  await wrapper.get('.search-to').setValue('14:31')
  await wrapper.get('form').trigger('submit')
  const date = new Intl.DateTimeFormat('sv-SE', { timeZone: 'Europe/Vienna' }).format()
  expect(wrapper.emitted('search')).toEqual([[{ number: '', date, amountCents: 1234, timeFrom: '14:30', timeTo: '14:31' }]])
})

it('zeigt bei ungültiger Zeitspanne die angewandten Filter der bisherigen Treffer', async () => {
  const filters = { date: '2026-12-19', number: '7', timeFrom: '12:00', timeTo: '13:00' }
  const wrapper = mount(SalesHistory, {
    props: { sales: [makeSale()], filters, searchNumber: filters.number, searchDate: filters.date },
  })
  await wrapper.get('.search-from').setValue('14:00')
  await wrapper.get('.history-search').trigger('submit')
  expect(wrapper.emitted('search')).toBeUndefined()
  expect(wrapper.get('.search-error').text()).toContain('Endzeit')
  expect(wrapper.get('.search-active').text()).toContain('Bisherige Treffer · 12:00–13:00')
  await wrapper.get('.search-from').setValue('12:15')
  await wrapper.get('.history-search').trigger('submit')
  expect(wrapper.emitted('search')?.[0]?.[0]).toMatchObject({ ...filters, timeFrom: '12:15' })
  expect(wrapper.find('.search-error').exists()).toBe(false)
})
