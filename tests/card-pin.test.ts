// @vitest-environment jsdom
import { invoke } from '@tauri-apps/api/core'
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import FiscalPanel from '../app/components/fiscal/FiscalPanel.vue'
import { fiscal as desktopFiscal } from '../app/components/fiscal/desktop'
import { cardPinInputError, isCardPin, needsCardPin } from '../app/components/fiscal/fiscal'
import type { CardPinStatus, FiscalReceipt, FiscalStatus, FiscalStorage, SignerInfo } from '../app/components/fiscal/types'

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }))
enableAutoUnmount(afterEach)

const CORRECT = '0042'
const WRONG = '1234'

/** Aufzeichnende Browserablagen: Jeder Schreibzugriff landet in `written`. */
let written: string[] = []
function recordingStorage(): Storage {
  const data = new Map<string, string>()
  return {
    get length() { return data.size },
    clear: () => data.clear(),
    getItem: key => data.get(key) ?? null,
    key: index => [...data.keys()][index] ?? null,
    removeItem: (key) => { data.delete(key) },
    setItem: (key, value) => {
      written.push(`${key}=${value}`)
      data.set(key, String(value))
    },
  }
}

beforeEach(() => {
  written = []
  vi.stubGlobal('localStorage', recordingStorage())
  vi.stubGlobal('sessionStorage', recordingStorage())
})
afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  vi.mocked(invoke).mockReset()
})

/**
 * Kartensimulator für die A-Trust a.sign RK CHIP: richtige PIN, Fehlversuchszähler
 * mit Sperre, fehlende Karte oder fehlender Leser, optional ohne sicheren Speicher.
 * Fehler kommen wie vom Backend als deutsche Strings.
 */
function cardSimulator(options: { secureStore?: boolean, production?: boolean, correct?: string, extra?: (base: { start: FiscalReceipt, okSigner: SignerInfo }) => Partial<FiscalStatus> } = {}) {
  const correct = options.correct ?? CORRECT
  let tries = 3
  let card: 'present' | 'missing' | 'no-reader' = 'present'
  let pin: CardPinStatus = { configured: false, sessionOnly: options.secureStore === false }
  let release: (() => void) | null = null
  let hold = false
  const start: FiscalReceipt = { receiptNumber: 'B-0', kind: 'start', createdAt: '2026-12-01T08:00:00.000Z', totalCents: 0, qrPayload: '_R1-AT1_IMBISS-01_B-0', signatureFailed: false }
  const okSigner: SignerInfo = { optionId: 'atrust', state: 'ok', certificateSerial: '3d1c9a7f', issuer: 'A-Trust', validUntil: '2029-01-01T00:00:00.000Z', checkedAt: '2026-12-01T08:00:00.000Z', message: null }

  let state: FiscalStatus = {
    mode: 'setup',
    business: { name: 'Imbuss', address: 'Hauptplatz 1, 8010 Graz', taxNumber: '12-345/6789' },
    registerId: 'IMBISS-01',
    signerOptions: [{ id: 'atrust', label: 'A-Trust a.sign RK CHIP', offline: true, hint: 'PC/SC' }],
    signer: null,
    cardPin: pin,
    aesChecksum: null,
    startReceipt: null,
    registration: null,
    startVerification: null,
    outage: null,
    due: { monthly: null, annual: null },
    annualVerificationPending: null,
    lastReceipt: null,
    lastDepExportAt: null,
  }
  if (options.production) {
    state = {
      ...state,
      mode: 'production',
      signer: okSigner,
      aesChecksum: 'Ab12Cd',
      startReceipt: start,
      registration: { registeredOn: '2026-12-01', reference: '', recordedAt: '2026-12-01T09:00:00.000Z' },
      startVerification: { receipt: 'start', receiptNumber: 'B-0', checkedOn: '2026-12-01', result: 'ok', checkedBy: 'Anna', note: '', recordedAt: '2026-12-01T09:10:00.000Z' },
      lastReceipt: start,
      lastDepExportAt: '2026-12-10T08:00:00.000Z',
    }
  }

  if (options.extra) state = { ...state, ...options.extra({ start, okSigner }) }

  const storage: FiscalStorage = {
    status: vi.fn(async () => structuredClone({ ...state, cardPin: pin })),
    configure: vi.fn(async (input) => {
      if (input.step === 'signer') state = { ...state, signer: { ...okSigner, state: 'unchecked', certificateSerial: null } }
    }),
    checkSigner: vi.fn(async () => {
      state = { ...state, signer: pin.configured ? okSigner : { ...okSigner, state: 'failed', certificateSerial: null, message: 'Karten-PIN fehlt.' } }
      return state.signer!
    }),
    saveCardPin: vi.fn(async (entered: string) => {
      if (hold) await new Promise<void>((resolve) => { release = resolve })
      if (card === 'no-reader') throw 'Kein Kartenleser gefunden. Leser anschließen und erneut versuchen.'
      if (card === 'missing') throw 'Keine Signaturkarte im Leser. Karte einstecken und erneut versuchen.'
      if (tries === 0) throw 'Die Karte ist gesperrt. Bitte mit der PUK bei A-Trust entsperren.'
      if (entered !== correct) {
        tries -= 1
        if (tries === 0) throw 'Falsche PIN. Die Karte ist jetzt gesperrt.'
        throw `Falsche PIN. Noch ${tries} Versuche.`
      }
      tries = 3
      pin = { configured: true, sessionOnly: options.secureStore === false }
      return pin
    }),
    createStartReceipt: vi.fn(),
    confirmRegistration: vi.fn(),
    recordStartVerification: vi.fn(),
    createSpecialReceipt: vi.fn(),
    exportDep: vi.fn(async () => null),
    beginOutage: vi.fn(),
    recoverSigner: vi.fn(),
  }

  return {
    storage,
    card(next: typeof card) { card = next },
    hold() { hold = true },
    release() { hold = false; release?.() },
    get pin() { return pin },
  }
}

function text(wrapper: VueWrapper): string {
  return wrapper.text().replace(/\u00a0/g, ' ').replace(/\s+/g, ' ')
}

async function mountPanel(sim: ReturnType<typeof cardSimulator>) {
  const wrapper = mount(FiscalPanel, { props: { storage: sim.storage, generateId: () => 'req-1' }, attachTo: document.body })
  await flushPromises()
  return wrapper
}

function pinInput(wrapper: VueWrapper) {
  return wrapper.find<HTMLInputElement>('.card-pin-input')
}

async function submitPin(wrapper: VueWrapper, value: string) {
  await pinInput(wrapper).setValue(value)
  await wrapper.find('.card-pin').trigger('submit')
  await flushPromises()
}

describe('Validierung der Karten-PIN', () => {
  it('akzeptiert genau vier oder sechs ASCII-Ziffern einschließlich führender Nullen', () => {
    for (const ok of ['0000', '0042', '123456', '000000']) expect(isCardPin(ok)).toBe(true)
    for (const bad of ['', '123', '12345', '1234567', '12a4', ' 1234', '1234 ', '١٢٣٤', '１２３４', '12-4', '12.4']) {
      expect(isCardPin(bad)).toBe(false)
    }
    expect(cardPinInputError('12a')).toMatch(/Ziffern/)
    expect(cardPinInputError('123')).toBeNull()
    expect(cardPinInputError('1234567')).toMatch(/6/)
    expect(needsCardPin('atrust')).toBe(true)
    expect(needsCardPin('card')).toBe(false)
  })

  it('weist ungültige PINs auch im Zustand ab, ohne das Backend zu fragen', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)
    const setup = wrapper.findComponent({ name: 'FiscalSetup' })
    expect(setup.exists()).toBe(true)
    for (const bad of ['12345', '1234567', '12a4', '１２３４']) {
      await pinInput(wrapper).setValue(bad)
      expect(wrapper.find('.save-card-pin').attributes('disabled')).toBeDefined()
      await wrapper.find('.card-pin').trigger('submit')
    }
    await flushPromises()
    expect(sim.storage.saveCardPin).not.toHaveBeenCalled()
  })
})

describe('Karten-PIN in Schritt 2', () => {
  it('zeigt das maskierte Feld mit Hinweis und richtet die PIN ein', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)
    const input = pinInput(wrapper)
    expect(input.attributes('type')).toBe('password')
    expect(input.attributes('inputmode')).toBe('numeric')
    expect(input.attributes('autocomplete')).toBe('off')
    expect(input.attributes('name')).toBeUndefined()
    expect(text(wrapper)).toContain('Karten-PIN')
    expect(text(wrapper)).toContain('4 oder 6 Ziffern · PIN der A-Trust a.sign RK CHIP')
    expect(text(wrapper)).toContain('Keine PIN eingerichtet.')
    expect(wrapper.find('.save-card-pin').text()).toBe('PIN speichern und prüfen')
    // Separate Zertifikatsprüfung bleibt erhalten.
    expect(wrapper.find('.check-signer').exists()).toBe(true)

    await submitPin(wrapper, CORRECT)
    expect(sim.storage.saveCardPin).toHaveBeenCalledExactlyOnceWith(CORRECT)
    expect(pinInput(wrapper).element.value).toBe('')
    expect(wrapper.find('.card-pin-ok').text()).toContain('PIN eingerichtet.')
    expect(text(wrapper)).toContain('Karten-PIN geprüft und sicher im Betriebssystem gespeichert.')
    expect(text(wrapper)).not.toContain(CORRECT)
    expect(wrapper.html()).not.toContain(CORRECT)

    // Danach funktioniert die Zertifikatsprüfung mit der übernommenen PIN.
    await wrapper.find('.check-signer').trigger('click')
    await flushPromises()
    expect(sim.storage.checkSigner).toHaveBeenCalledOnce()
    expect(text(wrapper)).toContain('Signaturgerät und Zertifikat geprüft.')
    expect(sim.storage.saveCardPin).toHaveBeenCalledOnce()
  })

  it('meldet falsche PIN, Restversuche und Sperre verständlich und leert das Feld', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)

    await submitPin(wrapper, WRONG)
    expect(wrapper.find('.fiscal-error').text()).toBe('Falsche PIN. Noch 2 Versuche.')
    expect(pinInput(wrapper).element.value).toBe('')

    await submitPin(wrapper, '9999')
    expect(wrapper.find('.fiscal-error').text()).toBe('Falsche PIN. Noch 1 Versuche.')
    await submitPin(wrapper, '8888')
    expect(wrapper.find('.fiscal-error').text()).toBe('Falsche PIN. Die Karte ist jetzt gesperrt.')
    await submitPin(wrapper, CORRECT)
    expect(wrapper.find('.fiscal-error').text()).toMatch(/gesperrt.*PUK/)
    expect(sim.pin.configured).toBe(false)
    expect(text(wrapper)).toContain('Keine PIN eingerichtet.')
    expect(pinInput(wrapper).element.value).toBe('')
  })

  it('meldet fehlende Karte und fehlenden Leser', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)
    sim.card('missing')
    await submitPin(wrapper, CORRECT)
    expect(wrapper.find('.fiscal-error').text()).toContain('Keine Signaturkarte im Leser')
    sim.card('no-reader')
    await submitPin(wrapper, CORRECT)
    expect(wrapper.find('.fiscal-error').text()).toContain('Kein Kartenleser gefunden')
    expect(pinInput(wrapper).element.value).toBe('')
  })

  it('zeigt niemals eine Backendmeldung, die die PIN enthält', async () => {
    const sim = cardSimulator()
    vi.mocked(sim.storage.saveCardPin).mockRejectedValueOnce(new Error(`PIN ${WRONG} abgelehnt`))
    const wrapper = await mountPanel(sim)
    await submitPin(wrapper, WRONG)
    expect(wrapper.find('.fiscal-error').text()).toBe('Karten-PIN konnte nicht geprüft werden. Karte und Kartenleser prüfen.')
    expect(wrapper.html()).not.toContain(WRONG)
  })

  it('weist deutlich auf die Speicherung nur für diese Sitzung hin', async () => {
    const sim = cardSimulator({ secureStore: false, correct: '004200' })
    const wrapper = await mountPanel(sim)
    await submitPin(wrapper, '004200')
    expect(sim.storage.saveCardPin).toHaveBeenCalledWith('004200')
    expect(wrapper.find('.card-pin-session').text()).toContain('nur für diese Sitzung')
    expect(text(wrapper)).toContain('Die PIN gilt nur bis zum Neustart der Kasse.')
  })

  it('übermittelt bei Mehrfachklick genau einmal', async () => {
    const sim = cardSimulator()
    sim.hold()
    const wrapper = await mountPanel(sim)
    await pinInput(wrapper).setValue(CORRECT)
    const form = wrapper.find('.card-pin')
    await form.trigger('submit')
    await form.trigger('submit')
    await wrapper.find('.save-card-pin').trigger('click')
    expect(pinInput(wrapper).element.value).toBe('')
    expect(pinInput(wrapper).attributes('disabled')).toBeDefined()
    expect(wrapper.find('.save-card-pin').text()).toBe('PIN wird geprüft …')
    sim.release()
    await flushPromises()
    expect(sim.storage.saveCardPin).toHaveBeenCalledOnce()
  })

  it('löst beim Neuladen des Status keinen Speicherversuch aus', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)
    await pinInput(wrapper).setValue(CORRECT)
    await wrapper.find('.reload-status').trigger('click')
    await flushPromises()
    await wrapper.find('.reload-status').trigger('click')
    await flushPromises()
    expect(sim.storage.status).toHaveBeenCalledTimes(3)
    expect(sim.storage.saveCardPin).not.toHaveBeenCalled()
  })

  it('leert das Feld beim Verlassen des Schritts', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)
    await pinInput(wrapper).setValue(CORRECT)
    await wrapper.findAll('.step')[0]!.trigger('click')
    expect(pinInput(wrapper).exists()).toBe(false)
    await wrapper.findAll('.step')[1]!.trigger('click')
    expect(pinInput(wrapper).element.value).toBe('')
    expect(sim.storage.saveCardPin).not.toHaveBeenCalled()
  })

  it('legt die PIN nirgends im Browser oder Formularzustand ab', async () => {
    const sim = cardSimulator()
    const log = vi.spyOn(console, 'log')
    const warn = vi.spyOn(console, 'warn')
    const fail = vi.spyOn(console, 'error')
    const setItem = vi.spyOn(Storage.prototype, 'setItem')
    const wrapper = await mountPanel(sim)
    await submitPin(wrapper, WRONG)
    await submitPin(wrapper, CORRECT)
    const stores = written.join('\n') + document.cookie
    expect(stores).not.toContain(CORRECT)
    expect(stores).not.toContain(WRONG)
    expect(setItem).not.toHaveBeenCalled()
    const setup = wrapper.findComponent({ name: 'FiscalSetup' })
    const forms = JSON.stringify((setup.props('fiscal') as { forms: unknown }).forms)
    expect(forms).not.toContain(CORRECT)
    expect(forms).not.toContain(WRONG)
    const statuses = await Promise.all(vi.mocked(sim.storage.status).mock.results.map(result => result.value))
    expect(JSON.stringify(statuses)).not.toContain(CORRECT)
    for (const spy of [log, warn, fail]) expect(JSON.stringify(spy.mock.calls)).not.toContain(CORRECT)
    expect(document.body.innerHTML).not.toContain(CORRECT)
  })
})

describe('Karten-PIN im Produktivbetrieb', () => {
  it('erlaubt bei Sitzungsspeicherung die erneute Eingabe ohne Änderung der Karte', async () => {
    const sim = cardSimulator({ secureStore: false, production: true })
    const wrapper = await mountPanel(sim)
    expect(wrapper.get('.fiscal-badge').text()).toBe('Karten-PIN fehlt')
    expect(wrapper.find('.card-pin-card').exists()).toBe(true)
    expect(wrapper.get('.special-training').attributes('disabled')).toBeDefined()
    await submitPin(wrapper, CORRECT)
    expect(wrapper.get('.special-training').attributes('disabled')).toBeUndefined()
    expect(wrapper.get('.fiscal-badge').text()).toBe('Produktivbetrieb')
    expect(sim.storage.saveCardPin).toHaveBeenCalledExactlyOnceWith(CORRECT)
    expect(sim.storage.configure).not.toHaveBeenCalled()
    expect(wrapper.find('.card-pin-session').exists()).toBe(true)
    expect(pinInput(wrapper).element.value).toBe('')
  })

  it('blendet die Eingabe bei sicher gespeicherter PIN aus', async () => {
    const sim = cardSimulator({ production: true })
    const wrapper = await mountPanel(sim)
    await submitPin(wrapper, CORRECT)
    expect(wrapper.find('.card-pin-card').exists()).toBe(false)
  })
})

describe('Fehlende PIN nach einem Neustart', () => {
  const registered = (stage: 'aes' | 'start' | 'registration') => ({ start, okSigner }: { start: FiscalReceipt, okSigner: SignerInfo }): Partial<FiscalStatus> => ({
    signer: okSigner,
    aesChecksum: 'Ab12Cd',
    startReceipt: stage === 'aes' ? null : start,
    registration: stage === 'registration' ? { registeredOn: '2026-12-01', reference: '', recordedAt: '2026-12-01T09:00:00.000Z' } : null,
    lastReceipt: stage === 'aes' ? null : start,
  })

  function stepLabels(wrapper: VueWrapper) {
    return wrapper.findAll('.step').map(step => step.text().replace(/\s+/g, ' '))
  }

  it('öffnet Schritt 2 vor dem Startbeleg und kehrt danach zum offenen Schritt zurück', async () => {
    const sim = cardSimulator({ secureStore: false, extra: registered('aes') })
    const wrapper = await mountPanel(sim)
    expect(wrapper.get('.step[aria-current="step"]').text()).toContain('Signaturgerät & Zertifikat')
    expect(stepLabels(wrapper)[1]).toContain('Schritt 2 · offen')
    expect(wrapper.find('.create-start').exists()).toBe(false)
    expect(wrapper.findAll('.step')[3]!.attributes('disabled')).toBeDefined()
    expect(wrapper.get('.pin-reentry').text()).toContain('Die registrierte Karte bleibt unverändert')
    expect(wrapper.get('.signer-facts').text()).not.toContain('Bereit')

    await submitPin(wrapper, CORRECT)
    expect(sim.storage.saveCardPin).toHaveBeenCalledOnce()
    expect(sim.storage.configure).not.toHaveBeenCalled()
    expect(sim.storage.checkSigner).not.toHaveBeenCalled()
    expect(wrapper.get('.step[aria-current="step"]').text()).toContain('Startbeleg')
    expect(wrapper.find('.create-start').exists()).toBe(true)
    expect(text(wrapper)).toContain('Die Einrichtung geht beim offenen Schritt weiter.')
  })

  it('verlangt die PIN auch nach Startbeleg und vor der abschließenden Startbelegprüfung', async () => {
    const sim = cardSimulator({ secureStore: false, extra: registered('registration') })
    const wrapper = await mountPanel(sim)
    expect(wrapper.get('.step[aria-current="step"]').text()).toContain('Signaturgerät & Zertifikat')
    expect(wrapper.find('.verification-form').exists()).toBe(false)
    expect(wrapper.findAll('.step')[5]!.attributes('disabled')).toBeDefined()
    // Registrierte Karte: Auswahl gesperrt, keine erneute Zertifikatsprüfung angeboten.
    expect(wrapper.findAll('.signer-option').every(option => option.attributes('disabled') !== undefined)).toBe(true)
    expect(wrapper.find('.check-signer').exists()).toBe(false)

    await wrapper.get('.reload-status').trigger('click')
    await flushPromises()
    expect(sim.storage.saveCardPin).not.toHaveBeenCalled()

    await submitPin(wrapper, CORRECT)
    expect(wrapper.get('.step[aria-current="step"]').text()).toContain('Startbeleg prüfen')
    expect(wrapper.find('.verification-form').exists()).toBe(true)
    expect(sim.storage.configure).not.toHaveBeenCalled()
    expect(stepLabels(wrapper)[1]).toContain('erledigt')
  })

  it('nennt nach der PIN die ausstehende Zertifikatsprüfung und macht sie sichtbar', async () => {
    const sim = cardSimulator()
    const wrapper = await mountPanel(sim)
    const scroll = vi.fn()
    ;(wrapper.get('.check-signer').element as HTMLElement).scrollIntoView = scroll
    await submitPin(wrapper, CORRECT)
    expect(wrapper.get('.fiscal-notice').text()).toContain('Als Nächstes unten „Signaturgerät prüfen“ tippen.')
    expect(scroll).toHaveBeenCalled()
    expect(document.activeElement).toBe(wrapper.get('.check-signer').element)
  })

  it('lässt den ausdrücklich erfassten Signaturausfall unverändert', async () => {
    const outage = { since: '2026-12-19T10:00:00.000Z', reason: 'Karte defekt', unsignedReceipts: 2, detected: false }
    const sim = cardSimulator({ production: true, extra: () => ({ outage }) })
    const wrapper = await mountPanel(sim)
    expect(wrapper.get('.fiscal-badge').text()).toBe('Signaturausfall')
    expect(wrapper.find('.outage-card').exists()).toBe(true)
    expect(wrapper.find('.card-pin-card').exists()).toBe(true)
  })
})

describe('Desktop-Adapter', () => {
  it('ruft ausschließlich save_card_pin auf, nie den fiscal-Befehl', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({ configured: true, sessionOnly: false })
    await expect(desktopFiscal.saveCardPin('0042')).resolves.toEqual({ configured: true, sessionOnly: false })
    expect(invoke).toHaveBeenCalledExactlyOnceWith('save_card_pin', { pin: '0042' })
  })

  it('lädt den Status ohne PIN-Bezug', async () => {
    vi.mocked(invoke).mockResolvedValueOnce({})
    await desktopFiscal.status()
    expect(invoke).toHaveBeenCalledExactlyOnceWith('fiscal', { request: { action: 'status' } })
  })
})
