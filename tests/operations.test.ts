// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import OperationsDialog from '../app/components/operations/OperationsDialog.vue'
import type {
  CashMovement,
  CashMovementKind,
  DailyReport,
  OperationsStorage,
  Shift,
} from '../app/components/operations/types'
import { useOperations } from '../app/components/operations/useOperations'
import type { FiscalStatus, FiscalStorage } from '../app/components/fiscal/types'

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-12-19T15:00:00.000Z'))
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function normalize(text: string): string {
  return text.replace(/\u00a0/g, ' ').replace(/\s+/g, ' ')
}

/** Speicherattrappe mit echter Saldenführung und idempotenten Buchungs-IDs. */
function createMemoryStorage(options: { cashSalesCents?: number, cashRefundCents?: number } = {}) {
  let open: Shift | null = null
  const closed: Shift[] = []
  const seen = new Map<string, Shift>()
  let nextShift = 1
  let nextMovement = 1
  const calls: string[] = []

  function recalc(shift: Shift): Shift {
    const deposit = shift.movements.filter(m => m.kind === 'deposit').reduce((s, m) => s + m.amountCents, 0)
    const withdrawal = shift.movements.filter(m => m.kind === 'withdrawal').reduce((s, m) => s + m.amountCents, 0)
    const totals = {
      tipCents: 0,
      openingCents: shift.openingCents,
      depositCents: deposit,
      withdrawalCents: withdrawal,
      cashSalesCents: options.cashSalesCents ?? 0,
      cashRefundCents: options.cashRefundCents ?? 0,
      expectedCents: 0,
    }
    totals.expectedCents = totals.openingCents + deposit - withdrawal + totals.cashSalesCents - totals.cashRefundCents
    return { ...shift, totals, movements: [...shift.movements] }
  }

  const storage = {
    getShift: vi.fn(async () => open),
    listShifts: vi.fn(async () => [...closed]),
    openShift: vi.fn(async (requestId: string, openingCents: number) => {
      calls.push(`open:${requestId}`)
      const known = seen.get(requestId)
      if (known) return known
      if (open) throw new Error('Es ist bereits eine Schicht offen.')
      open = recalc({
        openRequestId: requestId, closeRequestId: null, shiftId: nextShift++, status: 'open', openedAt: '2026-12-19T06:00:00.000Z', openingCents,
        closedAt: null, countedCents: null, expectedCents: null, differenceCents: null,
        openCardRefundCount: 0, openCardRefundCents: 0,
        totals: { tipCents: 0, openingCents, depositCents: 0, withdrawalCents: 0, cashSalesCents: 0, cashRefundCents: 0, expectedCents: 0 },
        movements: [],
      })
      seen.set(requestId, open)
      return open
    }),
    cashMovement: vi.fn(async (requestId: string, shiftId: number, kind: CashMovementKind, amountCents: number, reason: string) => {
      calls.push(`move:${requestId}`)
      const known = seen.get(requestId)
      if (known) return known
      if (!open || open.shiftId !== shiftId) throw new Error('Die Schicht ist nicht offen.')
      const movement: CashMovement = {
        movementId: nextMovement++, requestId, shiftId, createdAt: '2026-12-19T09:00:00.000Z', kind, amountCents, reason,
      }
      open = recalc({ ...open, movements: [...open.movements, movement] })
      seen.set(requestId, open)
      return open
    }),
    closeShift: vi.fn(async (requestId: string, shiftId: number, countedCents: number) => {
      calls.push(`close:${requestId}`)
      const known = seen.get(requestId)
      if (known) return known
      if (!open || open.shiftId !== shiftId) throw new Error('Die Schicht ist nicht offen.')
      const expected = open.totals.expectedCents
      const result: Shift = {
        ...open, closeRequestId: requestId, status: 'closed', closedAt: '2026-12-19T18:00:00.000Z',
        countedCents, expectedCents: expected, differenceCents: countedCents - expected,
      }
      open = null
      closed.unshift(result)
      seen.set(requestId, result)
      return result
    }),
    dailyReport: vi.fn(async (date: string) => emptyReport(date)),
    exportCsv: vi.fn(async (filename: string) => `/home/kasse/Berichte/${filename}`),
  } satisfies OperationsStorage

  return { storage, calls, get open() { return open }, closed }
}

function emptyReport(date = '2026-12-19'): DailyReport {
  return {
    date,
    generatedAt: '2026-12-19T19:00:00.000Z',
    sales: { count: 0, amountCents: 0 },
    reversals: { count: 0, amountCents: 0 },
    tipCents: 0, openCardRefundCents: 0, cardRefundsConfirmedCents: 0, confirmedCardRefunds: [],
    revenueCents: 0, depositsCents: 0, withdrawalsCents: 0, cashFlowCents: 0,
    payments: [
      { method: 'cash', salesCents: 0, reversalCents: 0, totalCents: 0 },
      { method: 'card', salesCents: 0, reversalCents: 0, totalCents: 0 },
    ],
    vat: [],
    receipts: [],
    movements: [],
    shifts: [],
    journal: [],
  }
}


type Storage = ReturnType<typeof createMemoryStorage>['storage']

async function mountDialog(storage: Storage, initialTab?: 'shift' | 'movement' | 'report') {
  const wrapper = mount(OperationsDialog, { props: { storage, initialTab } })
  await flushPromises()
  return wrapper
}

it('eröffnet ohne Schicht mit Wechselgeld und zeigt danach die Salden', async () => {
  const memory = createMemoryStorage()
  const wrapper = await mountDialog(memory.storage)

  expect(wrapper.get('.shift-state').text()).toBe('Keine Schicht offen')
  expect(wrapper.text()).toContain('Schicht eröffnen')
  expect(wrapper.get('.open-button').attributes('disabled')).toBeDefined()

  await wrapper.get('.opening-input').setValue('abc')
  expect(wrapper.text()).toContain('Bitte einen Betrag zwischen')
  await wrapper.findAll('.chip')[1]!.trigger('click')
  expect((wrapper.get('.opening-input').element as HTMLInputElement).value).toBe('150,00')
  await wrapper.get('.opening-input').setValue('150,5')
  await wrapper.get('form').trigger('submit')
  await flushPromises()

  expect(memory.storage.openShift).toHaveBeenCalledTimes(1)
  expect(memory.storage.openShift.mock.calls[0]![1]).toBe(15050)
  expect(wrapper.emitted('changed')).toHaveLength(1)
  expect(wrapper.get('.shift-state').text()).toBe('Schicht SCH-1 offen')
  expect(normalize(wrapper.get('.bal-opening').text())).toBe('€ 150,50')
  expect(normalize(wrapper.get('.bal-expected').text())).toBe('€ 150,50')
})

it('blockiert Doppeltipps beim Eröffnen', async () => {
  const memory = createMemoryStorage()
  let release!: () => void
  const original = memory.storage.openShift.getMockImplementation()!
  memory.storage.openShift.mockImplementationOnce(async (id, cents) => {
    await new Promise<void>(resolve => { release = resolve })
    return original(id, cents)
  })
  const wrapper = await mountDialog(memory.storage)
  await wrapper.get('.opening-input').setValue('100')
  await wrapper.get('form').trigger('submit')
  await wrapper.get('form').trigger('submit')
  await wrapper.get('.open-button').trigger('click')
  expect(memory.storage.openShift).toHaveBeenCalledTimes(1)
  expect(wrapper.get('.open-button').text()).toContain('Wird gespeichert')
  expect(wrapper.get('[aria-label="Dialog schließen"]').attributes('disabled')).toBeDefined()
  release()
  await flushPromises()
  expect(memory.open?.openingCents).toBe(10000)
})

it('bucht Einlage und Entnahme mit Pflichtgrund und aktualisiert den Sollbestand', async () => {
  const memory = createMemoryStorage({ cashSalesCents: 4560, cashRefundCents: 1010 })
  await memory.storage.openShift('seed', 15000)
  const wrapper = await mountDialog(memory.storage, 'movement')

  expect(normalize(wrapper.get('.bal-expected').text())).toBe('€ 185,50')
  await wrapper.get('.kind-deposit').trigger('click')
  await wrapper.get('.movement-amount').setValue('20')
  expect(wrapper.get('.movement-submit').attributes('disabled')).toBeDefined()
  await wrapper.get('.movement-reason').setValue('   ')
  expect(wrapper.get('.movement-submit').attributes('disabled')).toBeDefined()
  await wrapper.findAll('.chip')[0]!.trigger('click')
  expect(normalize(wrapper.get('.bal-after').text())).toBe('€ 205,50')
  await wrapper.get('form').trigger('submit')
  await flushPromises()

  expect(memory.storage.cashMovement).toHaveBeenLastCalledWith(expect.any(String), 1, 'deposit', 2000, 'Wechselgeld nachgelegt')
  expect(normalize(wrapper.get('.bal-expected').text())).toBe('€ 205,50')
  expect((wrapper.get('.movement-amount').element as HTMLInputElement).value).toBe('')

  await wrapper.get('.kind-withdrawal').trigger('click')
  await wrapper.get('.movement-amount').setValue('300')
  await wrapper.get('.movement-reason').setValue('Bankeinzahlung')
  expect(wrapper.text()).toContain('Entnahme übersteigt den Sollbestand')
  expect(wrapper.get('.movement-submit').attributes('disabled')).toBeDefined()
  await wrapper.get('.movement-amount').setValue('50,00')
  await wrapper.get('form').trigger('submit')
  await flushPromises()

  expect(memory.storage.cashMovement).toHaveBeenLastCalledWith(expect.any(String), 1, 'withdrawal', 5000, 'Bankeinzahlung')
  expect(normalize(wrapper.get('.bal-expected').text())).toBe('€ 155,50')
  const list = normalize(wrapper.get('ul.movement-list').text())
  expect(list).toContain('B-1')
  expect(list).toContain('+€ 20,00')
  expect(list).toContain('-€ 50,00')
  expect(wrapper.emitted('changed')).toHaveLength(2)

  await wrapper.get('.ops-tab--shift').trigger('click')
  expect(normalize(wrapper.get('.bal-deposit').text())).toBe('€ 20,00')
  expect(normalize(wrapper.get('.bal-withdrawal').text())).toBe('€ 50,00')
  expect(normalize(wrapper.get('.bal-sales').text())).toBe('€ 45,60')
  expect(normalize(wrapper.get('.bal-refunds').text())).toBe('€ 10,10')
})

it('ohne Schicht verweist der Bereich Kassenbewegung auf die Eröffnung', async () => {
  const memory = createMemoryStorage()
  const wrapper = await mountDialog(memory.storage, 'movement')
  expect(wrapper.text()).toContain('Keine Schicht offen')
  await wrapper.get('.panel .primary-button').trigger('click')
  expect(wrapper.get('.ops-tab--shift').attributes('aria-selected')).toBe('true')
  expect(memory.storage.cashMovement).not.toHaveBeenCalled()
})

it('zeigt beim Kassensturz einen Fehlbetrag vorzeichenrichtig und schließt nur nach Bestätigung', async () => {
  const memory = createMemoryStorage({ cashSalesCents: 1460, cashRefundCents: 1010 })
  await memory.storage.openShift('seed', 15000)
  const wrapper = await mountDialog(memory.storage)

  await wrapper.get('.start-close').trigger('click')
  await wrapper.get('.counted-input').setValue('149,50')
  const difference = wrapper.get('.difference')
  expect(difference.classes()).toContain('difference--shortage')
  expect(normalize(difference.text())).toBe('Fehlbetrag-€ 5,00')
  expect(wrapper.text()).toContain('Die Differenz wird mit dem Abschluss dauerhaft gespeichert')

  const confirm = wrapper.get('.confirm-close')
  expect(confirm.attributes('disabled')).toBeDefined()
  await confirm.trigger('click')
  expect(memory.storage.closeShift).not.toHaveBeenCalled()

  await wrapper.get('.confirm-check input').setValue(true)
  // Geänderter Betrag hebt die Bestätigung auf.
  await wrapper.get('.counted-input').setValue('157,50')
  expect(normalize(wrapper.get('.difference').text())).toBe('Überschuss+€ 3,00')
  expect(wrapper.get('.confirm-close').attributes('disabled')).toBeDefined()
  await wrapper.get('.counted-input').setValue('149,50')
  await wrapper.get('.confirm-check input').setValue(true)
  await wrapper.get('.close-form').trigger('submit')
  await flushPromises()

  expect(memory.storage.closeShift).toHaveBeenCalledWith(expect.any(String), 1, 14950)
  expect(wrapper.get('.shift-state').text()).toBe('Keine Schicht offen')
  const result = normalize(wrapper.get('.result').text())
  expect(result).toContain('SCH-1 abgeschlossen')
  expect(result).toContain('Soll € 154,50')
  expect(result).toContain('Ist € 149,50')
  expect(result).toContain('Fehlbetrag -€ 5,00')
  const row = normalize(wrapper.get('.history-table [data-shift-id="1"]').text())
  expect(row).toContain('€ 154,50')
  expect(row).toContain('-€ 5,00')
  expect(wrapper.emitted('changed')).toHaveLength(1)
})

it('zeigt eine stimmende Kasse und frühere Abschlüsse', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('a', 10000)
  await memory.storage.closeShift('b', 1, 10300)
  const wrapper = await mountDialog(memory.storage)
  const row = normalize(wrapper.get('[data-shift-id="1"]').text())
  expect(row).toContain('SCH-1')
  expect(row).toContain('+€ 3,00')
  await memory.storage.openShift('c', 10000)
  await wrapper.unmount()
  const again = await mountDialog(memory.storage)
  await again.get('.start-close').trigger('click')
  await again.get('.counted-input').setValue('100')
  expect(normalize(again.get('.difference').text())).toBe('Kasse stimmt€ 0,00')
})

it('wiederholt fehlgeschlagene Buchungen mit derselben Buchungs-ID und behält Eingaben', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('seed', 15000)
  const original = memory.storage.cashMovement.getMockImplementation()!
  memory.storage.cashMovement.mockImplementationOnce(async () => { throw new Error('Datenbank gesperrt.') })
  const wrapper = await mountDialog(memory.storage, 'movement')

  await wrapper.get('.movement-amount').setValue('12,30')
  await wrapper.get('.movement-reason').setValue('Wareneinkauf Brot')
  await wrapper.get('form').trigger('submit')
  await flushPromises()

  expect(wrapper.get('.ops-error').text()).toBe('Datenbank gesperrt.')
  expect((wrapper.get('.movement-amount').element as HTMLInputElement).value).toBe('12,30')
  expect((wrapper.get('.movement-reason').element as HTMLTextAreaElement).value).toBe('Wareneinkauf Brot')
  expect(wrapper.emitted('changed')).toBeUndefined()

  memory.storage.cashMovement.mockImplementation(original)
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  const ids = memory.storage.cashMovement.mock.calls.map(call => call[0])
  expect(ids).toHaveLength(2)
  expect(ids[0]).toBe(ids[1])
  expect(memory.open?.movements).toHaveLength(1)
  expect(wrapper.find('.ops-error').exists()).toBe(false)

  // Neue Buchung erhält eine neue ID.
  await wrapper.get('.movement-amount').setValue('1')
  await wrapper.get('.movement-reason').setValue('Wareneinkauf Salz')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(memory.storage.cashMovement.mock.calls[2]![0]).not.toBe(ids[0])
})

it('erkennt eine trotz Fehlermeldung gespeicherte Buchung und bucht nicht doppelt', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('seed', 15000)
  const original = memory.storage.cashMovement.getMockImplementation()!
  memory.storage.cashMovement.mockImplementationOnce(async (...args) => {
    await original(...args)
    throw new Error('Zeitüberschreitung')
  })
  const wrapper = await mountDialog(memory.storage, 'movement')
  await wrapper.get('.movement-amount').setValue('5')
  await wrapper.get('.movement-reason').setValue('Münzrollen')
  await wrapper.get('form').trigger('submit')
  await flushPromises()

  expect(wrapper.find('.ops-error').exists()).toBe(false)
  expect(wrapper.emitted('changed')).toHaveLength(1)
  expect(memory.open?.movements).toHaveLength(1)
  expect(normalize(wrapper.get('.bal-expected').text())).toBe('€ 145,00')
})

it('verwendet bei unklarem Ausgang dieselbe ID auch nach geänderter Eingabe', async () => {
  const memory = createMemoryStorage()
  const ids = ['id-1', 'id-2', 'id-3']
  const ops = useOperations(memory.storage, () => {}, () => ids.shift()!)
  memory.storage.openShift.mockImplementationOnce(async () => { throw new Error('Verbindung verloren') })
  memory.storage.getShift.mockImplementationOnce(async () => { throw new Error('Verbindung verloren') })

  expect(await ops.openShift(10000)).toBe(false)
  expect(ops.error.value).toBe('Verbindung verloren')
  expect(await ops.openShift(12000)).toBe(true)
  expect(memory.storage.openShift.mock.calls.map(call => call[0])).toEqual(['id-1', 'id-1'])

  // Eindeutiger Fehler (Speicher erreichbar, nichts gebucht): neue Eingabe, neue ID.
  memory.storage.cashMovement.mockImplementationOnce(async () => { throw new Error('Abgelehnt') })
  expect(await ops.cashMovement('deposit', 100, 'A')).toBe(false)
  expect(await ops.cashMovement('deposit', 200, 'B')).toBe(true)
  expect(memory.storage.cashMovement.mock.calls.map(call => call[0])).toEqual(['id-2', 'id-3'])
})

it('erkennt einen trotz Fehler gespeicherten Abschluss über die Abschlussliste', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('seed', 10000)
  const original = memory.storage.closeShift.getMockImplementation()!
  memory.storage.closeShift.mockImplementationOnce(async (...args) => {
    await original(...args)
    throw new Error('Antwort verloren')
  })
  const changed = vi.fn()
  const ops = useOperations(memory.storage, changed)
  await ops.init()
  expect(await ops.closeShift(9000)).toBe(true)
  expect(ops.shift.value).toBeNull()
  expect(ops.lastClosed.value?.differenceCents).toBe(-1000)
  expect(ops.error.value).toBe('')
  expect(changed).toHaveBeenCalledTimes(1)
  expect(memory.storage.closeShift).toHaveBeenCalledTimes(1)
})

it('zeigt Ladefehler, ohne den Dialog zu sperren, und schließt per Escape', async () => {
  const memory = createMemoryStorage()
  memory.storage.getShift.mockRejectedValueOnce('Datenbank nicht erreichbar')
  const wrapper = await mountDialog(memory.storage)
  expect(wrapper.get('[role="alert"]').text()).toBe('Datenbank nicht erreichbar')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await wrapper.get('.ops-actions .secondary-button').trigger('click')
  expect(wrapper.emitted('close')).toHaveLength(2)
})

it('wechselt Bereiche per Pfeiltaste und lädt den Bericht erst bei Bedarf', async () => {
  const memory = createMemoryStorage()
  const wrapper = await mountDialog(memory.storage)
  expect(memory.storage.dailyReport).not.toHaveBeenCalled()
  await wrapper.get('.ops-tabs').trigger('keydown', { key: 'ArrowLeft' })
  await flushPromises()
  expect(wrapper.get('.ops-tab--report').attributes('aria-selected')).toBe('true')
  expect(memory.storage.dailyReport).toHaveBeenCalledWith('2026-12-19')
  expect(wrapper.text()).toContain('An diesem Tag gibt es keine Buchungen.')
})

it('behält Eingaben beim Wechsel zwischen den Bereichen', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('seed', 10000)
  const wrapper = await mountDialog(memory.storage, 'movement')
  await wrapper.get('.movement-amount').setValue('7,00')
  await wrapper.get('.ops-tab--shift').trigger('click')
  await wrapper.get('.ops-tab--movement').trigger('click')
  expect((wrapper.get('.movement-amount').element as HTMLInputElement).value).toBe('7,00')
})

it('behandelt eine andere Schichteröffnung nach einem Fehler nicht als eigene Bestätigung', async () => {
  const memory = createMemoryStorage()
  const changed = vi.fn()
  const ops = useOperations(memory.storage, changed, () => 'eigene')
  await ops.init()
  await memory.storage.openShift('fremde', 10000)
  expect(await ops.openShift(10000)).toBe(false)
  expect(changed).not.toHaveBeenCalled()
  expect(ops.error.value).toContain('bereits eine Schicht offen')
})

it('gleicht eine Einlage nach verlorener Antwort und Statusabfrage beim erneuten Öffnen ab', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('open', 10000)
  const save = memory.storage.cashMovement.getMockImplementation()!
  const wrapper = await mountDialog(memory.storage, 'movement')
  memory.storage.cashMovement.mockImplementationOnce(async (...args) => {
    await save(...args)
    throw new Error('Antwort verloren')
  })
  memory.storage.getShift.mockRejectedValueOnce('Abgleich nicht erreichbar')
  await wrapper.get('.kind-deposit').trigger('click')
  await wrapper.get('.movement-amount').setValue('5')
  await wrapper.get('.movement-reason').setValue('Wechselgeld')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(wrapper.text()).toContain('ungeklärt')
  await wrapper.get('.ops-actions button').trigger('click')
  expect(wrapper.emitted('close')).toHaveLength(1)
  wrapper.unmount()
  const reopened = await mountDialog(memory.storage, 'movement')
  expect(reopened.get('.movement-recovery').text()).toContain('Bereits gebucht')
  expect(reopened.find('.movement-submit').exists()).toBe(false)
  expect(reopened.find('.retry-movement').exists()).toBe(false)
  await reopened.get('.acknowledge').trigger('click')
  await flushPromises()
  expect(memory.storage.cashMovement).toHaveBeenCalledTimes(1)
  expect(memory.open?.movements).toHaveLength(1)
  expect(memory.open?.totals.expectedCents).toBe(10500)
  expect(reopened.get('.movement-submit').attributes('disabled')).toBeDefined()
})

it('wiederholt eine ungebuchte Vormerkung nach Dialogwechsel nur mit ursprünglicher ID', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('open', 10000)
  const first = await mountDialog(memory.storage, 'movement')
  memory.storage.cashMovement.mockRejectedValueOnce('Fehler')
  memory.storage.getShift.mockRejectedValueOnce('Unklar')
  await first.get('.movement-amount').setValue('5')
  await first.get('.movement-reason').setValue('Bank')
  await first.get('form').trigger('submit')
  await flushPromises()
  first.unmount()
  const next = await mountDialog(memory.storage, 'movement')
  await next.get('.retry-movement').trigger('click')
  await flushPromises()
  expect(memory.storage.cashMovement.mock.calls[0]).toEqual(memory.storage.cashMovement.mock.calls[1])
  expect(memory.open?.totals.expectedCents).toBe(9500)
})

it('verwirft den Entnahmeentwurf bei einem Schichtwechsel im selben Dialog', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('open', 10000)
  const dialog = await mountDialog(memory.storage, 'movement')
  await dialog.get('.movement-amount').setValue('100')
  await dialog.get('.movement-reason').setValue('Bank')
  await dialog.get('.ops-tab--shift').trigger('click')
  await dialog.get('.start-close').trigger('click')
  await dialog.get('.counted-input').setValue('100')
  await dialog.get('.confirm-check input').setValue(true)
  await dialog.get('.close-form').trigger('submit')
  await flushPromises()
  await dialog.get('.opening-input').setValue('100')
  await dialog.get('form').trigger('submit')
  await flushPromises()
  await dialog.get('.ops-tab--movement').trigger('click')
  expect(memory.open?.shiftId).toBe(2)
  expect((dialog.get('.movement-amount').element as HTMLInputElement).value).toBe('')
  expect((dialog.get('.movement-reason').element as HTMLTextAreaElement).value).toBe('')
  expect(dialog.get('.movement-submit').attributes('disabled')).toBeDefined()
})

it('zeigt unbekannten Schichtstatus und lädt Schicht und Verlauf erneut', async () => {
  const memory = createMemoryStorage()
  await memory.storage.openShift('open', 10000)
  memory.storage.getShift.mockRejectedValueOnce('Fehler Schicht')
  memory.storage.listShifts.mockRejectedValueOnce('Fehler Verlauf')
  const dialog = await mountDialog(memory.storage)
  expect(dialog.get('.shift-state').text()).toContain('unbekannt')
  expect(dialog.text()).not.toContain('wird geladen')
  expect(dialog.text()).toContain('Fehler Verlauf')
  await dialog.get('.retry-shift').trigger('click')
  await flushPromises()
  expect(dialog.get('.shift-state').text()).toContain('SCH-1 offen')
  expect(dialog.find('.retry-history').exists()).toBe(false)
})

it('zeigt den CSV-Pfad nach einem Belegkopffehler im anderen Tab', async () => {
  const memory = createMemoryStorage()
  const dialog = await mountDialog({
    ...memory.storage,
    ...{ business: async () => ({ name: 'Stand', address: 'Wien', registerId: '1' }),
      saveBusiness: async () => { throw new Error('Belegkopffehler') } },
  })
  await dialog.get('.ops-tab--business').trigger('click')
  await flushPromises()
  await dialog.get('form.profile').trigger('submit')
  await flushPromises()
  expect(dialog.text()).toContain('Belegkopffehler')
  await dialog.get('.ops-tab--report').trigger('click')
  await flushPromises()
  await dialog.get('.export-csv').trigger('click')
  await flushPromises()
  expect(dialog.text()).not.toContain('Belegkopffehler')
  expect(dialog.get('.ops-notice').text()).toContain('/home/kasse/Berichte/')
})

it('macht den Dialog während der Sonderbelegvorschau inert, hält den Fokus darin und stellt ihn wieder her', async () => {
  const start = {
    receiptNumber: 'CASHBOX-DEMO-1-Receipt-ID-1', kind: 'start' as const, createdAt: '2016-03-11T02:57:08.000Z', totalCents: 0, signatureFailed: false,
    qrPayload: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-1_2016-03-11T03:57:08_0,00_0,00_0,00_0,00_0,00_4r1iIdZG_82424e8077297aa3_cg8hNU5ihto=_rKThZdYRoO4cyowsAK3KQjmgXg9cA3XmGVnR53EtYloroivDePObBTlGy6XhAOx2d4ZROEMcGI5crmBGLo0mBA==',
  }
  const status: FiscalStatus = {
    mode: 'production', business: { name: 'Stand', address: 'Wien', taxNumber: '12-345/6789' }, registerId: 'CASHBOX-DEMO-1',
    signerOptions: [], signer: null, cardPin: { configured: false, sessionOnly: false }, aesChecksum: 'x', startReceipt: start,
    registration: { registeredOn: '2016-03-11', reference: '', recordedAt: '2016-03-11T05:00:00.000Z' },
    startVerification: null, outage: null, due: { monthly: null, annual: null }, annualVerificationPending: null,
    lastReceipt: start, lastDepExportAt: null,
  }
  const createSpecialReceipt = vi.fn(async () => start)
  const fiscal = {
    status: async () => status, findSpecial: async () => start, configure: vi.fn(), checkSigner: vi.fn(),
    createStartReceipt: vi.fn(), confirmRegistration: vi.fn(), recordStartVerification: vi.fn(), createSpecialReceipt,
    exportDep: vi.fn(), beginOutage: vi.fn(), recoverSigner: vi.fn(),
  } as unknown as FiscalStorage
  const memory = createMemoryStorage()
  const dialog = mount(OperationsDialog, {
    props: {
      storage: { ...memory.storage, fiscal, business: async () => ({ name: 'Stand', address: 'Wien', registerId: 'CASHBOX-DEMO-1' }), saveBusiness: async () => {} },
      initialTab: 'fiscal',
    },
    attachTo: document.body,
  })
  await flushPromises()
  const opener = dialog.findAll('button').find(button => button.text() === 'Startbeleg')!
  ;(opener.element as HTMLElement).focus()
  await opener.trigger('click')
  await flushPromises()

  const preview = document.querySelector<HTMLElement>('[aria-labelledby="special-receipt-title"]')!
  expect(preview).not.toBeNull()
  expect(dialog.find('.ops-backdrop').attributes('inert')).toBeDefined()
  expect(document.activeElement).toBe(preview)

  const buttons = [...preview.querySelectorAll<HTMLButtonElement>('button:not([disabled])')]
  const tab = (shiftKey = false) => window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey, bubbles: true, cancelable: true }))
  buttons.at(-1)!.focus()
  tab()
  expect(document.activeElement).toBe(buttons[0])
  tab(true)
  expect(document.activeElement).toBe(buttons.at(-1))

  // Fokus, der doch in den Hintergrund gelangt, kehrt in die Vorschau zurück.
  ;(dialog.find('.special-zero').element as HTMLElement).focus()
  expect(preview.contains(document.activeElement)).toBe(true)
  expect(createSpecialReceipt).not.toHaveBeenCalled()

  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  await flushPromises()
  expect(document.querySelector('[aria-labelledby="special-receipt-title"]')).toBeNull()
  expect(dialog.find('.ops-backdrop').attributes('inert')).toBeUndefined()
  expect(document.activeElement).toBe(opener.element)
  dialog.unmount()
})

it('zeigt den Anfangsbestand ohne zusätzliche Einlage in beiden Bewegungslisten', async () => {
  const { storage } = createMemoryStorage()
  const shift = await storage.openShift('seed', 12345)
  const movement = await mountDialog(storage, 'movement')
  expect(normalize(movement.get('.movement-list li').text())).toContain('Anfangsbestand€ 123,45')
  const report = emptyReport()
  report.shifts = [shift]
  report.journal.push({
    entryId: 1, kind: 'shift_open', shiftId: shift.shiftId, createdAt: shift.openedAt,
    saleId: null, movementId: null, amountCents: 12345, cashCents: 0, tipCents: 0,
  })
  storage.dailyReport.mockResolvedValue(report)
  const dialog = await mountDialog(storage, 'report')
  expect(normalize(dialog.get('.movements-table tbody').text())).toContain('Anfangsbestand€ 123,45')
})

it('speichert den Tastaturmodus über den optionalen Einstellungsadapter', async () => {
  const { storage } = createMemoryStorage()
  const settings = { get: vi.fn(), save: vi.fn() }
  const dialog = await mountDialog({ ...storage, ...{ settings } })
  await dialog.get('.ops-tab--settings').trigger('click')
  await dialog.findAll('.keyboard-modes button')[1]!.trigger('click')
  await flushPromises()
  expect(settings.save).toHaveBeenCalledWith(expect.any(String), { keyboard: 'always' })
  expect(dialog.emitted('settings')).toEqual([[{ keyboard: 'always' }]])
})

it('übernimmt die optionale Münzliste und verwirft sie bei manueller Betragsänderung', async () => {
  const { storage } = createMemoryStorage()
  const wrapper = await mountDialog(storage)
  const dialog = wrapper.get<HTMLDialogElement>('dialog')
  dialog.element.showModal = vi.fn()
  dialog.element.close = vi.fn()
  await wrapper.get('.count-open').trigger('click')
  await dialog.findAll('.counts input')[2]!.setValue('2')
  await dialog.findAll('.counts input').at(-1)!.setValue('3')
  expect(normalize(dialog.text())).toContain('200,03')
  await dialog.get('.count-footer button:last-child').trigger('click')
  expect(wrapper.get<HTMLInputElement>('.opening-input').element.value).toBe('200,03')
  await wrapper.get('.opening-input').setValue('200')
  await wrapper.get('form').trigger('submit')
  await flushPromises()
  expect(storage.openShift).toHaveBeenCalledWith(expect.any(String), 20000)
})
