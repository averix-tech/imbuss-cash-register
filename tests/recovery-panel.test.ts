// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import RecoveryPanel from '../app/components/recovery/RecoveryPanel.vue'
import { classify, describeProblem, isBackupSummary } from '../app/components/recovery/recovery'
import type { BackupSummary, RecoveryStorage } from '../app/components/recovery/types'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const PASSWORD = 'Kraut-und-Rueben-42'
const PATH = 'E:\\Sicherung\\kasse-2026-12-19.sicherung'
const summary: BackupSummary = {
  createdAt: '2026-12-19T15:30:00.000Z', generation: 412, registerId: 'IMBISS-1',
  lastFiscalReceipt: '1873', salesCount: 1873, parkedCount: 2,
}

function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej })
  return { promise, resolve, reject }
}

function setup(overrides: Partial<RecoveryStorage> = {}) {
  const storage = {
    exportProtected: vi.fn(async () => summary),
    inspectProtected: vi.fn(async () => summary),
    restoreProtected: vi.fn(async () => summary),
    ...overrides,
  }
  const panel = mount(RecoveryPanel, { props: { storage } })
  return { storage, panel }
}

async function fillExport(panel: ReturnType<typeof setup>['panel'], password = PASSWORD, confirmation = password) {
  await panel.get('.export-path').setValue(PATH)
  await panel.get('.export-password').setValue(password)
  await panel.get('.export-confirm').setValue(confirmation)
}

async function inspect(panel: ReturnType<typeof setup>['panel'], password = PASSWORD) {
  await panel.get('.inspect-path').setValue(PATH)
  await panel.get('.inspect-password').setValue(password)
  await panel.findAll('form')[1]!.trigger('submit')
  await flushPromises()
}

const inputValue = (panel: ReturnType<typeof setup>['panel'], selector: string) =>
  (panel.get(selector).element as HTMLInputElement).value

it('erklärt automatische Kopie, externe Sicherung und Kontinuitätsprüfung', () => {
  const { panel } = setup()
  const text = panel.get('.recovery-info').text()
  expect(text).toContain('Automatische Kopie')
  expect(text).toContain('Externe geschützte Sicherung')
  expect(text).toContain('nicht automatisch frei')
  expect(text).toContain('Kontinuitätsprüfung')
  expect(panel.text()).not.toMatch(/überschreibt|wird überschrieben/)
  expect(panel.get('.export-password').attributes('type')).toBe('password')
  expect(panel.get('.inspect-password').attributes('type')).toBe('password')
})

it('erstellt eine Sicherung nur mit gültigem Ziel und bestätigtem Passwort und leert die Passwörter', async () => {
  const log = vi.spyOn(console, 'log')
  const { storage, panel } = setup()
  await panel.findAll('form')[0]!.trigger('submit')
  expect(panel.text()).toContain('gültigen Zielpfad')
  await fillExport(panel, 'kurz', 'kurz')
  expect(panel.get('.export-password-error').text()).toContain('mindestens 10 Zeichen')
  await panel.get('.export-confirm').setValue('kurz')
  await fillExport(panel, PASSWORD, PASSWORD + 'x')
  expect(panel.get('.export-password-error').text()).toContain('stimmen nicht überein')
  expect(panel.get('.export-button').attributes('disabled')).toBeDefined()
  await panel.get('.export-confirm').setValue(PASSWORD)
  await panel.findAll('form')[0]!.trigger('submit')
  await flushPromises()
  expect(storage.exportProtected).toHaveBeenCalledExactlyOnceWith(PATH, PASSWORD)
  expect(panel.get('.export-done').text()).toContain('erst nach erfolgreicher Prüfung')
  expect(inputValue(panel, '.export-password')).toBe('')
  expect(inputValue(panel, '.export-confirm')).toBe('')
  expect(panel.html()).not.toContain(PASSWORD)
  expect(log).not.toHaveBeenCalled()

  await panel.get('.inspect-exported').trigger('click')
  expect(inputValue(panel, '.inspect-path')).toBe(PATH)
  expect(inputValue(panel, '.inspect-password')).toBe('')
})

it('zeigt nach erfolgreicher Prüfung alle Kennzahlen und stellt erst nach ausdrücklicher Bestätigung wieder her', async () => {
  const { storage, panel } = setup()
  const busy: boolean[] = []
  expect(panel.find('.restore-button').exists()).toBe(false)
  expect(panel.get('.restore-locked').text()).toContain('erst nach einer erfolgreichen Prüfung')
  await inspect(panel)
  expect(storage.inspectProtected).toHaveBeenCalledExactlyOnceWith(PATH, PASSWORD)
  const facts = panel.get('.backup-summary').text()
  expect(facts).toContain('19.12.2026')
  expect(panel.get('.sum-register').text()).toBe('IMBISS-1')
  expect(panel.get('.sum-receipt').text()).toBe('1873')
  expect(panel.get('.sum-sales').text()).toBe('1873 Verkäufe')
  expect(panel.get('.sum-parked').text()).toBe('2 Bestellungen')

  expect(panel.get('.restore-button').attributes('disabled')).toBeDefined()
  await panel.get('.restore-button').trigger('click')
  expect(panel.find('.restore-confirm').exists()).toBe(false)
  await panel.get('.restore-ack').setValue(true)
  await panel.get('.restore-button').trigger('click')
  expect(storage.restoreProtected).not.toHaveBeenCalled()
  await panel.get('.restore-confirm-button').trigger('click')
  await flushPromises()
  expect(storage.restoreProtected).toHaveBeenCalledExactlyOnceWith(PATH, PASSWORD, summary)
  expect(panel.emitted('restored')).toEqual([[summary]])
  for (const [value] of panel.emitted('busy') as [boolean][]) busy.push(value)
  expect(busy).toEqual([true, false, true, false])
  const done = panel.get('.restore-done').text()
  expect(done).toContain('Verkauf bleibt gesperrt')
  expect(done).toContain('Kontinuitätsprüfung')
  expect(done).toContain('1873')
  expect(inputValue(panel, '.inspect-password')).toBe('')
  expect(panel.find('.restore-button').exists()).toBe(false)
})

it('macht Prüfung und Bestätigung nach geänderten Eingaben ungültig', async () => {
  const { storage, panel } = setup()
  await inspect(panel)
  await panel.get('.restore-ack').setValue(true)
  await panel.get('.restore-button').trigger('click')
  await panel.get('.inspect-path').setValue(PATH + '.alt')
  expect(panel.find('.backup-summary').exists()).toBe(false)
  expect(panel.find('.restore-confirm-button').exists()).toBe(false)
  await panel.get('.inspect-path').setValue(PATH)
  expect(panel.find('.restore-button').exists()).toBe(false)
  await inspect(panel)
  expect((panel.get('.restore-ack').element as HTMLInputElement).checked).toBe(false)
  await panel.get('.inspect-password').setValue(PASSWORD + '!')
  expect(panel.find('.restore-button').exists()).toBe(false)
  expect(storage.restoreProtected).not.toHaveBeenCalled()
})

it('verwirft ein Prüfergebnis, wenn die Datei während der Prüfung geändert wurde', async () => {
  const pending = deferred<BackupSummary>()
  const { panel } = setup({ inspectProtected: vi.fn(() => pending.promise) })
  await panel.get('.inspect-path').setValue(PATH)
  await panel.get('.inspect-password').setValue(PASSWORD)
  await panel.findAll('form')[1]!.trigger('submit')
  ;(panel.vm as unknown as { $: { setupState: { source: string } } }).$.setupState.source = PATH + '.neu'
  pending.resolve(summary)
  await flushPromises()
  expect(panel.find('.backup-summary').exists()).toBe(false)
})

it.each([
  ['beschädigte Sicherung', 'Prüfsumme ungültig: Datei beschädigt', 'beschädigt oder unvollständig', 'neueste intakte Sicherung'],
  ['falsches Passwort', { code: 'wrong_password', message: 'auth tag mismatch' }, 'Passwort passt nicht', 'Groß-/Kleinschreibung'],
  ['fehlendes Medium', 'No such file or directory (os error 2)', 'nicht erreichbar', 'USB-Stick'],
])('meldet bei der Prüfung %s ohne Erfolg und ohne Wiederherstellung', async (_name, failure, message, step) => {
  const { storage, panel } = setup({ inspectProtected: vi.fn(async () => { throw failure }) })
  await inspect(panel)
  const alert = panel.get('.inspect-error')
  expect(alert.text()).toContain('konnte nicht geprüft werden')
  expect(alert.text()).toContain(message)
  expect(alert.text()).toContain(step)
  expect(panel.find('.inspect-done').exists()).toBe(false)
  expect(panel.find('.restore-button').exists()).toBe(false)
  expect(inputValue(panel, '.inspect-password')).toBe('')
  expect(storage.restoreProtected).not.toHaveBeenCalled()
})

it('meldet Platzmangel und fehlendes Medium beim Erstellen mit nächsten Schritten', async () => {
  const exportProtected = vi.fn()
    .mockRejectedValueOnce('No space left on device (os error 28)')
    .mockRejectedValueOnce(new Error('Laufwerk E: nicht verfügbar'))
  const { panel } = setup({ exportProtected })
  await fillExport(panel)
  await panel.findAll('form')[0]!.trigger('submit')
  await flushPromises()
  expect(panel.get('.export-error').text()).toContain('Sicherung wurde nicht erstellt')
  expect(panel.get('.export-error').text()).toContain('zu wenig Speicherplatz')
  expect(panel.get('.export-error').text()).toContain('Anderes Speichermedium')
  expect(panel.find('.export-done').exists()).toBe(false)
  expect(inputValue(panel, '.export-password')).toBe('')
  await fillExport(panel)
  await panel.findAll('form')[0]!.trigger('submit')
  await flushPromises()
  expect(panel.get('.export-error').text()).toContain('nicht erreichbar')
})

it('meldet Platzmangel bei der Wiederherstellung ohne Erfolg und verlangt eine neue Prüfung', async () => {
  const { storage, panel } = setup({ restoreProtected: vi.fn(async () => { throw 'Datenträger voll' }) })
  await inspect(panel)
  await panel.get('.restore-ack').setValue(true)
  await panel.get('.restore-button').trigger('click')
  await panel.get('.restore-confirm-button').trigger('click')
  await flushPromises()
  expect(storage.restoreProtected).toHaveBeenCalledTimes(1)
  expect(panel.get('.inspect-error').text()).toContain('Wiederherstellung wurde nicht abgeschlossen')
  expect(panel.get('.inspect-error').text()).toContain('Speicherplatz auf dem Kassengerät')
  expect(panel.emitted('restored')).toBeUndefined()
  expect(panel.find('.restore-done').exists()).toBe(false)
  expect(panel.find('.restore-button').exists()).toBe(false)
})

it('meldet keinen Erfolg, wenn der wiederhergestellte Stand von der Prüfung abweicht', async () => {
  const { panel } = setup({ restoreProtected: vi.fn(async () => ({ ...summary, generation: 400 })) })
  await inspect(panel)
  await panel.get('.restore-ack').setValue(true)
  await panel.get('.restore-button').trigger('click')
  await panel.get('.restore-confirm-button').trigger('click')
  await flushPromises()
  expect(panel.get('.inspect-error').text()).toContain('weicht von der geprüften Sicherung ab')
  expect(panel.emitted('restored')).toBeUndefined()
})

it('behandelt unvollständige Rückmeldungen nicht als erstellte Sicherung', async () => {
  const { panel } = setup({ exportProtected: vi.fn(async () => ({ ...summary, generation: -1 })) })
  await fillExport(panel)
  await panel.findAll('form')[0]!.trigger('submit')
  await flushPromises()
  expect(panel.find('.export-done').exists()).toBe(false)
  expect(panel.get('.export-error').text()).toContain('keine vollständige Rückmeldung')
})

it('verhindert Doppeltipps und parallele Aktionen', async () => {
  const exporting = deferred<BackupSummary>()
  const { storage, panel } = setup({ exportProtected: vi.fn(() => exporting.promise) })
  await fillExport(panel)
  await panel.get('.inspect-path').setValue(PATH)
  await panel.get('.inspect-password').setValue(PASSWORD)
  const form = panel.findAll('form')[0]!
  await Promise.all([form.trigger('submit'), form.trigger('submit')])
  await panel.findAll('form')[1]!.trigger('submit')
  expect(storage.exportProtected).toHaveBeenCalledTimes(1)
  expect(storage.inspectProtected).not.toHaveBeenCalled()
  expect(panel.get('.export-button').text()).toContain('wird geschrieben')
  expect(panel.get('.inspect-button').attributes('disabled')).toBeDefined()
  expect(panel.get('.export-path').attributes('disabled')).toBeDefined()
  expect(panel.emitted('busy')).toEqual([[true]])
  exporting.resolve(summary)
  await flushPromises()
  expect(panel.emitted('busy')).toEqual([[true], [false]])

  const restoring = deferred<BackupSummary>()
  storage.restoreProtected.mockImplementation(() => restoring.promise)
  await inspect(panel)
  await panel.get('.restore-ack').setValue(true)
  await panel.get('.restore-button').trigger('click')
  const confirm = panel.get('.restore-confirm-button')
  await Promise.all([confirm.trigger('click'), confirm.trigger('click')])
  expect(storage.restoreProtected).toHaveBeenCalledTimes(1)
  restoring.resolve(summary)
  await flushPromises()
  expect(panel.emitted('restored')).toHaveLength(1)
})

it('blendet ein vom Backend gespiegeltes Passwort in Fehlertexten aus', async () => {
  const { panel } = setup({ inspectProtected: vi.fn(async () => { throw `Unerwarteter Fehler mit ${PASSWORD}` }) })
  await inspect(panel)
  expect(panel.get('.inspect-error').text()).toContain('•••')
  expect(panel.html()).not.toContain(PASSWORD)
})

it('ordnet typische Fehlertexte zu und prüft Zusammenfassungen streng', () => {
  expect(classify('Falsches Passwort')).toBe('wrong_password')
  expect(classify(new Error('ENOSPC: no space left'))).toBe('no_space')
  expect(classify('Permission denied (os error 13)')).toBe('access_denied')
  expect(classify('Datenstand veraltet: Generation kleiner als Kasse')).toBe('continuity')
  expect(classify('irgendwas')).toBeNull()
  expect(describeProblem('irgendwas', 'export').steps.join(' ')).toContain('erfolgreichen Prüfung')
  expect(isBackupSummary(summary)).toBe(true)
  expect(isBackupSummary({ ...summary, createdAt: 'gestern' })).toBe(false)
  expect(isBackupSummary({ ...summary, salesCount: -1 })).toBe(false)
  expect(isBackupSummary({ ...summary, registerId: null, lastFiscalReceipt: null })).toBe(true)
})

it('erkennt die leere Generation und schützt einen offenen Entwurf bei der Übernahme', async () => {
  const { storage, panel } = setup({ inspectProtected: vi.fn(async () => ({
    ...summary, generation: 0, salesCount: 0, parkedCount: 0, lastFiscalReceipt: null,
  })) })
  await panel.setProps({ draftOpen: true })
  await inspect(panel)
  expect(panel.get('.sum-generation').text()).toContain('Generation 0')
  await panel.get('.restore-ack').setValue(true)
  expect(panel.get('.restore-button').attributes('disabled')).toBeDefined()
  expect(storage.restoreProtected).not.toHaveBeenCalled()
  await panel.get('.secondary-button:not(.inspect-button):not(.inspect-exported)').trigger('click')
  expect(inputValue(panel, '.inspect-password')).toBe('')
  expect(panel.find('.restore-zone').exists()).toBe(false)
})
