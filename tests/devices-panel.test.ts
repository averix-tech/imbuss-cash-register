// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { invoke } from '@tauri-apps/api/core'
import DevicesPanel from '../app/components/devices/DevicesPanel.vue'
import { devices } from '../app/components/devices/desktop'
import {
  DEVICE_TIMEOUTS,
  DeviceTimeoutError,
  deviceErrorText,
  isQueueUnclear,
  type DeviceConfig,
  type DeviceStorage,
} from '../app/components/devices/types'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
enableAutoUnmount(afterEach)
afterEach(() => {
  vi.useRealTimers()
  vi.resetAllMocks()
})

/** Nur Zeitgeber vortäuschen; flushPromises bleibt so lauffähig. */
function fakeTimers() {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
}

/** Eine Geräteanfrage, die nie zurückkehrt. */
function never<T = void>(): Promise<T> {
  return new Promise<T>(() => {})
}

const STUCK = 'WARTESCHLANGE_UNKLAR: Der Auftrag für „EPSON TM-T20III“ hängt noch in der Windows-Warteschlange und konnte nicht gelöscht werden.'

/** Simulierter Adapter: merkt sich Aufrufe, echte Geräte sind nicht nötig. */
function adapter(config: DeviceConfig = { printer: null, drawerEnabled: false }, printers = ['EPSON TM-T20III', 'Microsoft Print to PDF']) {
  let stored = { ...config }
  const storage = {
    listPrinters: vi.fn(async () => [...printers]),
    getDeviceTested: vi.fn(async () => false),
    setDeviceTested: vi.fn(async () => {}),
    getDeviceConfig: vi.fn(async () => ({ ...stored })),
    saveDeviceConfig: vi.fn(async (next: DeviceConfig) => { stored = { ...next } }),
    testPrinter: vi.fn(async () => {}),
    openDrawer: vi.fn(async () => {}),
  } satisfies DeviceStorage
  return storage
}

async function panel(storage: DeviceStorage) {
  const view = mount(DevicesPanel, { props: { storage } })
  await flushPromises()
  return view
}

function button(view: VueWrapper, selector: string) {
  return view.get(selector)
}

function deferred() {
  let resolve!: () => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<void>((ok, fail) => { resolve = ok; reject = fail })
  return { promise, resolve, reject }
}

describe('DevicesPanel', () => {
  it('listet Drucker, speichert die Auswahl und gibt erst danach den Testbon frei', async () => {
    const storage = adapter()
    const view = await panel(storage)
    const radios = view.findAll('[role=radio]')
    expect(radios.map(r => r.text())).toEqual(['EPSON TM-T20III', 'Microsoft Print to PDF'])
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
    expect(button(view, '.dv-save').attributes('disabled')).toBeDefined()

    await radios[0]!.trigger('click')
    await view.get('.dv-toggle input').setValue(true)
    expect(radios[0]!.attributes('aria-checked')).toBe('true')
    expect(view.text()).toContain('Erst die Auswahl speichern')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()

    await button(view, '.dv-save').trigger('click')
    await flushPromises()
    expect(storage.saveDeviceConfig).toHaveBeenCalledWith({ printer: 'EPSON TM-T20III', drawerEnabled: true })
    expect(view.text()).toContain('Gespeichert')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeUndefined()
  })

  it('verlangt die ausdrückliche Bestätigung des Papierausdrucks', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    expect(storage.testPrinter).toHaveBeenCalledTimes(1)
    expect(view.get('.dv-question').text()).toContain('vollständig und lesbar')
    expect(view.emitted('tested')).toBeUndefined()

    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(view.emitted('tested')).toEqual([[{ printer: 'EPSON TM-T20III', drawer: 'none' }]])
    expect(view.get('.dv-passed').text()).toContain('Gerätetest bestanden')
    expect(view.text()).toContain('Keine Kassenlade eingerichtet')
  })

  it('zeigt bei fehlgeschlagenem Testdruck Hilfe und wiederholt ohne Buchung', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    storage.testPrinter.mockRejectedValueOnce('Drucker meldet: Papierende.')
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    const alert = view.get('[role=alert]')
    expect(alert.text()).toContain('Papierende')
    expect(alert.text()).toContain('Papierrolle eingelegt')
    expect(alert.text()).toContain('bucht nichts')
    expect(button(view, '.dv-test-print').text()).toBe('Testbon erneut drucken')

    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(storage.testPrinter).toHaveBeenCalledTimes(2)
    expect(storage.saveDeviceConfig).not.toHaveBeenCalled()
    expect(view.emitted('tested')).toHaveLength(1)
  })

  it('wertet „Nicht gedruckt“ als Fehler mit Wiederholung', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-no').trigger('click')
    expect(view.get('[role=alert]').text()).toContain('nicht lesbar gedruckt')
    expect(view.emitted('tested')).toBeUndefined()
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeUndefined()
  })

  it('schützt vor Doppeltipps während Druck und Speichern', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const pending = deferred()
    storage.testPrinter.mockReturnValueOnce(pending.promise)
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await button(view, '.dv-test-print').trigger('click')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
    expect(button(view, '.dv-test-print').text()).toContain('Druckt')
    expect(button(view, '.dv-refresh').attributes('disabled')).toBeDefined()
    for (const radio of view.findAll('[role=radio]')) expect(radio.attributes('disabled')).toBeDefined()
    expect(storage.testPrinter).toHaveBeenCalledTimes(1)
    pending.resolve()
    await flushPromises()

    const save = deferred()
    storage.saveDeviceConfig.mockReturnValueOnce(save.promise)
    await view.findAll('[role=radio]')[1]!.trigger('click')
    await button(view, '.dv-save').trigger('click')
    await button(view, '.dv-save').trigger('click')
    expect(storage.saveDeviceConfig).toHaveBeenCalledTimes(1)
    save.resolve()
    await flushPromises()
  })

  it('testet die Lade erst nach dem Testbon und verlangt die Bestätigung der Öffnung', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: true })
    storage.openDrawer.mockRejectedValueOnce(new Error('Keine Antwort vom Lade-Anschluss.'))
    const view = await panel(storage)
    expect(button(view, '.dv-test-drawer').attributes('disabled')).toBeDefined()

    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(view.emitted('tested')).toBeUndefined()

    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()
    expect(view.get('[role=alert]').text()).toContain('Keine Antwort vom Lade-Anschluss.')
    expect(view.get('[role=alert]').text()).toContain('Schloss der Lade')
    expect(button(view, '.dv-test-drawer').text()).toBe('Lade erneut öffnen')

    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()
    await button(view, '.dv-drawer-no').trigger('click')
    expect(view.get('[role=alert]').text()).toContain('nicht aufgesprungen')

    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()
    expect(view.get('.dv-question').text()).toContain('tatsächlich aufgesprungen')
    await button(view, '.dv-drawer-yes').trigger('click')
    await flushPromises()
    expect(storage.openDrawer).toHaveBeenCalledTimes(3)
    expect(view.emitted('tested')).toEqual([[{ printer: 'EPSON TM-T20III', drawer: 'confirmed' }]])
  })

  it('setzt den Test nach geänderter Einstellung zurück', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(view.find('.dv-passed').exists()).toBe(true)

    await view.findAll('[role=radio]')[1]!.trigger('click')
    await button(view, '.dv-save').trigger('click')
    await flushPromises()
    expect(view.find('.dv-passed').exists()).toBe(false)
    expect(button(view, '.dv-test-print').text()).toBe('Testbon drucken')
  })

  it('behält bei Speicherfehler die bisherige Einstellung und erlaubt Verwerfen', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    storage.saveDeviceConfig.mockRejectedValueOnce('Datei gesperrt.')
    const view = await panel(storage)
    await view.findAll('[role=radio]')[1]!.trigger('click')
    await button(view, '.dv-save').trigger('click')
    await flushPromises()
    expect(view.get('.dv-error').text()).toBe('Datei gesperrt. Die bisherige Einstellung bleibt aktiv.')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
    await view.get('.dv-secondary:not(.dv-refresh)').trigger('click')
    expect(view.findAll('[role=radio]')[0]!.attributes('aria-checked')).toBe('true')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeUndefined()
  })

  it('sperrt bei fehlendem Drucker den Test, hebt die Bestätigung auf und testet nach Wiederanschluss neu', async () => {
    const storage = adapter({ printer: 'Bondrucker Stand', drawerEnabled: false }, [])
    const view = await panel(storage)
    expect(view.get('[role=radio]').text()).toContain('nicht gefunden')
    expect(view.text()).toContain('meldet sich gerade nicht')
    expect(view.emitted('reset')).toHaveLength(1)
    expect(view.emitted('pending')).toEqual([[true]])
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
    expect(view.get('.dv-print-missing').text()).toContain('Drucker nicht gefunden')
    await button(view, '.dv-test-print').trigger('click')
    expect(storage.testPrinter).not.toHaveBeenCalled()

    storage.listPrinters.mockResolvedValueOnce(['Bondrucker Stand'])
    await button(view, '.dv-refresh').trigger('click')
    await flushPromises()
    expect(view.get('[role=radio]').text()).toContain('gespeichert')
    expect(view.text()).not.toContain('meldet sich gerade nicht')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeUndefined()
    expect(button(view, '.dv-test-print').text()).toBe('Testbon drucken')
    expect(view.get('.dv-pending').text()).toContain('nicht abgeschlossen')

    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(view.emitted('tested')).toEqual([[{ printer: 'Bondrucker Stand', drawer: 'none' }]])
    expect(view.emitted('pending')!.at(-1)).toEqual([false])
  })

  it('hebt eine bestätigte Freigabe auf, wenn der Drucker beim Aktualisieren fehlt', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    const resets = view.emitted('reset')!.length
    storage.listPrinters.mockResolvedValueOnce([])
    await button(view, '.dv-refresh').trigger('click')
    await flushPromises()
    expect(view.emitted('reset')).toHaveLength(resets + 1)
    expect(view.find('.dv-passed').exists()).toBe(false)
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
  })

  it('meldet einen Ladefehler verständlich und lädt erneut', async () => {
    const storage = adapter({ printer: null, drawerEnabled: false }, [])
    storage.listPrinters.mockRejectedValueOnce('Druckerdienst nicht erreichbar.')
    const view = await panel(storage)
    expect(view.get('[role=alert]').text()).toContain('Druckerdienst nicht erreichbar.')
    await button(view, '.dv-refresh').trigger('click')
    await flushPromises()
    expect(view.find('[role=alert]').exists()).toBe(false)
    expect(view.text()).toContain('Kein Drucker gefunden')
  })

  it('bereinigt Gerätenamen und Konfiguration aus dem Backend', async () => {
    const storage = adapter()
    storage.listPrinters.mockResolvedValueOnce(['  EPSON  ', 'EPSON', '​', 42 as unknown as string])
    storage.getDeviceConfig.mockResolvedValueOnce({ printer: '   ', drawerEnabled: 'ja' as unknown as boolean })
    const view = await panel(storage)
    expect(view.findAll('[role=radio]').map(r => r.text())).toEqual(['EPSON'])
    expect((view.get('.dv-toggle input').element as HTMLInputElement).checked).toBe(false)
  })

  it('erklärt die getrennte Druckerwahl im Systemdruckdialog und verlangt die Prüfung vor jedem Druck', async () => {
    const view = await panel(adapter())
    const info = view.get('.dv-info').text()
    expect(info).toContain('Windows-Druckdialog')
    expect(info).toContain('80 mm')
    expect(info).toContain('Vor jedem Druck')
    expect(info).not.toContain('merkt sich')
  })

  it('beendet eine hängende Geräteliste nach der Wartezeit und erlaubt neues Laden', async () => {
    fakeTimers()
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    storage.listPrinters.mockReturnValueOnce(never())
    const view = mount(DevicesPanel, { props: { storage } })
    await flushPromises()
    expect(view.emitted('busy')).toEqual([[true]])
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.list - 1)
    expect(view.find('[role=alert]').exists()).toBe(false)
    await vi.advanceTimersByTimeAsync(1)
    expect(view.emitted('busy')!.at(-1)).toEqual([false])
    expect(view.get('[role=alert]').text()).toContain('antwortet nicht')
    expect(button(view, '.dv-refresh').attributes('disabled')).toBeUndefined()

    await button(view, '.dv-refresh').trigger('click')
    await flushPromises()
    expect(view.find('[role=alert]').exists()).toBe(false)
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeUndefined()
  })

  it('beendet einen hängenden Testbon, wiederholt ihn nie und sperrt bis zur geprüften Warteschlange', async () => {
    fakeTimers()
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const view = await panel(storage)
    storage.testPrinter.mockReturnValueOnce(never())
    await button(view, '.dv-test-print').trigger('click')
    expect(view.emitted('busy')!.at(-1)).toEqual([true])
    expect(view.emitted('pending')).toEqual([[true]])

    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.print)
    expect(view.emitted('busy')!.at(-1)).toEqual([false])
    const warning = view.get('.dv-unclear')
    expect(warning.attributes('role')).toBe('alert')
    expect(warning.text()).toContain('Testbon unklar')
    expect(warning.text()).toContain('Keine Antwort vom Bondrucker')
    expect(warning.text()).toContain('Druckwarteschlange öffnen')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
    expect(button(view, '.dv-refresh').attributes('disabled')).toBeUndefined()

    await button(view, '.dv-test-print').trigger('click')
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.print * 3)
    expect(storage.testPrinter).toHaveBeenCalledTimes(1)
    expect(view.emitted('tested')).toBeUndefined()

    // Speichern oder Aktualisieren hebt die Sperre nicht auf.
    await button(view, '.dv-refresh').trigger('click')
    await flushPromises()
    expect(view.find('.dv-unclear').exists()).toBe(true)
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()

    await button(view, '.dv-queue-ok').trigger('click')
    expect(view.find('.dv-unclear').exists()).toBe(false)
    expect(view.get('[role=alert]').text()).toContain('Nur drucken, wenn die Warteschlange leer ist')
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeUndefined()
    expect(view.emitted('pending')!.at(-1)).toEqual([true])

    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(storage.testPrinter).toHaveBeenCalledTimes(2)
    expect(view.emitted('pending')!.at(-1)).toEqual([false])
  })

  it('zeigt einen nicht löschbaren Ladenauftrag getrennt, ohne Präfix und ohne Aufforderung zum erneuten Öffnen', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: true })
    storage.openDrawer.mockRejectedValueOnce(STUCK)
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()

    const warning = view.get('.dv-unclear')
    expect(warning.text()).toContain('Ladenöffnung unklar')
    expect(warning.text()).toContain('hängt noch in der Windows-Warteschlange')
    expect(view.text()).not.toContain('WARTESCHLANGE_UNKLAR')
    expect(view.text()).not.toContain('Danach erneut öffnen')
    expect(view.text()).not.toContain('Schloss der Lade')
    expect(button(view, '.dv-test-drawer').attributes('disabled')).toBeDefined()
    expect(button(view, '.dv-test-print').attributes('disabled')).toBeDefined()
    expect(view.emitted('pending')!.at(-1)).toEqual([true])

    await button(view, '.dv-test-drawer').trigger('click')
    expect(storage.openDrawer).toHaveBeenCalledTimes(1)

    await button(view, '.dv-queue-ok').trigger('click')
    expect(view.get('[role=alert]').text()).toContain('Nur öffnen, wenn die Warteschlange leer ist')
    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()
    await button(view, '.dv-drawer-yes').trigger('click')
    await flushPromises()
    expect(storage.openDrawer).toHaveBeenCalledTimes(2)
    expect(view.emitted('tested')).toEqual([[{ printer: 'EPSON TM-T20III', drawer: 'confirmed' }]])
  })

  it('beendet einen hängenden Ladentest nach der Wartezeit ohne Wiederholung', async () => {
    fakeTimers()
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: true })
    storage.openDrawer.mockReturnValueOnce(never())
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    await button(view, '.dv-test-drawer').trigger('click')
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.drawer)
    expect(view.emitted('busy')!.at(-1)).toEqual([false])
    expect(view.get('.dv-unclear').text()).toContain('Keine Antwort von der Kassenlade')
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.drawer * 3)
    expect(storage.openDrawer).toHaveBeenCalledTimes(1)
  })

  it('meldet die ausstehende Ladenbestätigung nach einem neuen Testbon', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: true })
    const view = await panel(storage)
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()
    await button(view, '.dv-drawer-yes').trigger('click')
    await flushPromises()
    expect(view.emitted('pending')!.at(-1)).toEqual([false])

    // Fehlertest: neuer Testbon hebt auch die Ladenbestätigung auf.
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(view.emitted('tested')).toHaveLength(1)
    expect(view.emitted('pending')!.at(-1)).toEqual([true])
    expect(view.get('.dv-drawer-due').text()).toContain('kein „Lade öffnen“')
    expect(view.get('.dv-pending').text()).toContain('Testbon und Lade')

    await button(view, '.dv-test-drawer').trigger('click')
    await flushPromises()
    await button(view, '.dv-drawer-yes').trigger('click')
    await flushPromises()
    expect(view.emitted('tested')).toHaveLength(2)
    expect(view.emitted('pending')!.at(-1)).toEqual([false])
    expect(view.find('.dv-pending').exists()).toBe(false)
  })

  it('zeigt keine bestandene Prüfung, wenn die Bestätigung nicht gespeichert wurde', async () => {
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    const view = await panel(storage)
    storage.setDeviceTested.mockRejectedValueOnce('Bestätigung fehlgeschlagen')
    await button(view, '.dv-test-print').trigger('click')
    await flushPromises()
    await button(view, '.dv-print-yes').trigger('click')
    await flushPromises()
    expect(view.get('.dv-error').text()).toContain('Bestätigung fehlgeschlagen')
    expect(view.find('.dv-passed').exists()).toBe(false)
    expect(view.emitted('tested')).toBeUndefined()
    expect(view.emitted('pending')!.at(-1)).toEqual([true])
  })

  it('meldet eine ausbleibende Antwort beim Speichern und hebt die Bestätigung auf', async () => {
    fakeTimers()
    const storage = adapter({ printer: 'EPSON TM-T20III', drawerEnabled: false })
    storage.saveDeviceConfig.mockReturnValueOnce(never())
    const view = await panel(storage)
    await view.findAll('[role=radio]')[1]!.trigger('click')
    await button(view, '.dv-save').trigger('click')
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.save)
    expect(view.emitted('busy')!.at(-1)).toEqual([false])
    expect(view.get('.dv-error').text()).toContain('Ob gespeichert wurde, ist unklar')
    expect(view.emitted('reset')).toHaveLength(1)
  })
})

describe('Tauri-Anbindung', () => {
  it('begrenzt die Wartezeit auf eine ausbleibende Antwort und wiederholt nichts', async () => {
    fakeTimers()
    vi.mocked(invoke).mockReturnValue(never())
    const drawer = devices.openDrawer()
    const outcome = drawer.catch((error: unknown) => error)
    await vi.advanceTimersByTimeAsync(DEVICE_TIMEOUTS.drawer)
    const error = await outcome
    expect(error).toBeInstanceOf(DeviceTimeoutError)
    expect(isQueueUnclear(error)).toBe(true)
    expect(deviceErrorText(error)).toContain('Keine Antwort von der Kassenlade')
    expect(vi.mocked(invoke)).toHaveBeenCalledTimes(1)
    expect(vi.getTimerCount()).toBe(0)
  })

  it('erkennt das Präfix unklarer Aufträge und blendet es aus', () => {
    expect(isQueueUnclear(STUCK)).toBe(true)
    expect(isQueueUnclear(new Error(STUCK))).toBe(true)
    expect(isQueueUnclear('Bondrucker meldet Papiermangel.')).toBe(false)
    expect(deviceErrorText(STUCK)).toMatch(/^Der Auftrag/)
    expect(deviceErrorText('Papiermangel')).toBe('Papiermangel')
  })

  it('ruft die vereinbarten Befehle auf', async () => {
    vi.mocked(invoke).mockResolvedValue(undefined)
    const config = { printer: 'EPSON', drawerEnabled: true }
    await devices.listPrinters()
    await devices.getDeviceConfig()
    await devices.saveDeviceConfig(config)
    await devices.testPrinter()
    await devices.getDeviceTested()
    await devices.setDeviceTested(config, true)
    await devices.openDrawer()
    await devices.openDrawer(true)
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ['list_printers'],
      ['get_device_config'],
      ['save_device_config', { config }],
      ['test_printer'],
      ['get_device_tested'],
      ['set_device_tested', { config, tested: true }],
      ['open_drawer', { test: false, requestId: expect.any(String) }],
      ['open_drawer', { test: true }],
    ])
  })
})
