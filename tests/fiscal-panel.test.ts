// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import FiscalPanel from '../app/components/fiscal/FiscalPanel.vue'
import {
  currentStep,
  depBackupOverdue,
  formatDuration,
  hoursSince,
  registerIdError,
  setupSteps,
  taxNumberError,
} from '../app/components/fiscal/fiscal'
import type {
  FiscalReceipt,
  FiscalReceiptKind,
  FiscalStatus,
  FiscalStorage,
  SpecialReceiptKind,
} from '../app/components/fiscal/types'

enableAutoUnmount(afterEach)
beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-12-19T10:00:00.000Z'))
})
afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

function text(wrapper: VueWrapper): string {
  return wrapper.text().replace(/\u00a0/g, ' ').replace(/\s+/g, ' ')
}

function emptyStatus(): FiscalStatus {
  return {
    mode: 'setup',
    business: null,
    registerId: null,
    signerOptions: [{ id: 'card', label: 'Signaturkarte im Kartenleser', offline: true }],
    signer: null,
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
}

/**
 * Testablage mit Backend-Regeln: Produktivbetrieb erst nach positiv
 * protokollierter Startbeleg-Prüfung, idempotente Vorgangs-IDs, Ausfall und
 * Sammelbeleg.
 */
function createStorage(initial: Partial<FiscalStatus> = {}) {
  let state: FiscalStatus = { ...emptyStatus(), ...initial }
  let counter = 0
  const receipts = new Map<string, FiscalReceipt>()
  const fail: Partial<Record<keyof FiscalStorage, Error>> = {}
  const pending: Partial<Record<keyof FiscalStorage, Promise<void>>> = {}
  let confirmProduction = true
  let signerWorks = true

  function receipt(requestId: string, kind: FiscalReceiptKind): FiscalReceipt {
    const known = receipts.get(requestId)
    if (known) return known
    counter += 1
    const created: FiscalReceipt = {
      receiptNumber: `B-${counter}`,
      kind,
      createdAt: new Date().toISOString(),
      totalCents: 0,
      qrPayload: `_R1-AT1_${state.registerId}_B-${counter}`,
      signatureFailed: !!state.outage && kind !== 'collective',
    }
    receipts.set(requestId, created)
    state = { ...state, lastReceipt: created }
    return created
  }

  async function gate(name: keyof FiscalStorage) {
    await pending[name]
    const error = fail[name]
    if (error) throw error
  }

  const storage: FiscalStorage = {
    status: vi.fn(async () => {
      await gate('status')
      return structuredClone(state)
    }),
    configure: vi.fn(async (input) => {
      await gate('configure')
      if (input.step === 'business') state = { ...state, business: input.business, registerId: input.registerId }
      if (input.step === 'signer') state = { ...state, signer: { optionId: input.signerId, state: 'unchecked', certificateSerial: null, issuer: null, validUntil: null, checkedAt: null, message: null } }
      if (input.step === 'aes') state = { ...state, aesChecksum: 'Ab12Cd' }
    }),
    checkSigner: vi.fn(async () => {
      await gate('checkSigner')
      const signer = signerWorks
        ? { optionId: 'card', state: 'ok' as const, certificateSerial: '3d1c9a7f', issuer: 'Test-CA', validUntil: '2029-01-01T00:00:00.000Z', checkedAt: new Date().toISOString(), message: null }
        : { optionId: 'card', state: 'failed' as const, certificateSerial: null, issuer: null, validUntil: null, checkedAt: new Date().toISOString(), message: 'Keine Karte im Leser.' }
      state = { ...state, signer }
      return signer
    }),
    createStartReceipt: vi.fn(async (requestId) => {
      await gate('createStartReceipt')
      const created = receipt(requestId, 'start')
      state = { ...state, startReceipt: created }
      return created
    }),
    confirmRegistration: vi.fn(async (input) => {
      await gate('confirmRegistration')
      state = { ...state, registration: { ...input, recordedAt: new Date().toISOString() } }
    }),
    recordStartVerification: vi.fn(async (input) => {
      await gate('recordStartVerification')
      const record = { ...input, recordedAt: new Date().toISOString() }
      if (input.receipt === 'annual') {
        state = { ...state, annualVerificationPending: input.result === 'ok' ? null : state.annualVerificationPending }
        return
      }
      state = {
        ...state,
        startVerification: record,
        mode: input.result === 'ok' && confirmProduction ? 'production' : 'setup',
      }
    }),
    createSpecialReceipt: vi.fn(async (requestId, kind: SpecialReceiptKind) => {
      await gate('createSpecialReceipt')
      const created = receipt(requestId, kind)
      if (kind === 'monthly') state = { ...state, due: { ...state.due, monthly: null } }
      if (kind === 'annual') state = { ...state, due: { ...state.due, annual: null }, annualVerificationPending: created }
      if (state.outage) state = { ...state, outage: { ...state.outage, unsignedReceipts: state.outage.unsignedReceipts + 1 } }
      return created
    }),
    exportDep: vi.fn(async () => {
      await gate('exportDep')
      state = { ...state, lastDepExportAt: new Date().toISOString() }
      return { path: '/media/usb/dep-IMBISS-01.json', receiptCount: counter, structureValid: true, chainValid: true, issues: [] }
    }),
    beginOutage: vi.fn(async (_requestId, reason) => {
      await gate('beginOutage')
      if (!state.outage) state = { ...state, outage: { since: new Date().toISOString(), reason, unsignedReceipts: 0, detected: false } }
    }),
    recoverSigner: vi.fn(async (requestId) => {
      await gate('recoverSigner')
      if (!signerWorks) throw new Error('Signaturkarte antwortet nicht.')
      const created = receipt(requestId, 'collective')
      state = { ...state, outage: null }
      return created
    }),
  }

  return {
    storage,
    fail,
    pending,
    get state() { return state },
    set state(next: FiscalStatus) { state = next },
    noProduction() { confirmProduction = false },
    signer(works: boolean) { signerWorks = works },
  }
}

function productionStatus(extra: Partial<FiscalStatus> = {}): Partial<FiscalStatus> {
  const start: FiscalReceipt = { receiptNumber: 'B-0', kind: 'start', createdAt: '2026-12-01T08:00:00.000Z', totalCents: 0, qrPayload: '_R1-AT1_IMBISS-01_B-0', signatureFailed: false }
  return {
    mode: 'production',
    business: { name: 'Imbuss-Bude', address: 'Hauptplatz 1, 8010 Graz', taxNumber: '12-345/6789' },
    registerId: 'IMBISS-01',
    signer: { optionId: 'card', state: 'ok', certificateSerial: '3d1c9a7f', issuer: 'Test-CA', validUntil: '2029-01-01T00:00:00.000Z', checkedAt: '2026-12-01T08:00:00.000Z', message: null },
    aesChecksum: 'Ab12Cd',
    startReceipt: start,
    registration: { registeredOn: '2026-12-01', reference: '', recordedAt: '2026-12-01T09:00:00.000Z' },
    startVerification: { receipt: 'start', receiptNumber: 'B-0', checkedOn: '2026-12-01', result: 'ok', checkedBy: 'Anna', note: '', recordedAt: '2026-12-01T09:10:00.000Z' },
    lastReceipt: start,
    lastDepExportAt: '2026-12-10T08:00:00.000Z',
    ...extra,
  }
}

async function mountPanel(memory: ReturnType<typeof createStorage>) {
  let id = 0
  const wrapper = mount(FiscalPanel, { props: { storage: memory.storage, generateId: () => `req-${++id}` } })
  await flushPromises()
  return wrapper
}

async function fillBusiness(wrapper: VueWrapper, registerId = 'IMBISS-01') {
  const inputs = wrapper.findAll('.business-form input')
  await inputs[0]!.setValue('Imbuss-Bude')
  await inputs[1]!.setValue('12-345/6789')
  await inputs[2]!.setValue('Hauptplatz 1, 8010 Graz')
  await inputs[3]!.setValue(registerId)
}

describe('Hilfsfunktionen', () => {
  it('prüft Kassen-ID und Steuernummer', () => {
    expect(registerIdError('IMBISS-01')).toBeNull()
    expect(registerIdError('KASSE_1')).toMatch(/Unterstrich/)
    expect(registerIdError(' ')).toMatch(/Kassen-ID/)
    expect(registerIdError('A'.repeat(41))).toMatch(/40/)
    expect(taxNumberError('12-345/6789')).toBeNull()
    expect(taxNumberError('ATU12345678')).toBeNull()
    expect(taxNumberError('12345')).toMatch(/Format/)
  })

  it('leitet den offenen Schritt nur aus dem Status ab', () => {
    const status = { ...emptyStatus(), ...productionStatus(), mode: 'setup' as const, startVerification: null }
    expect(currentStep(status)).toBe('verification')
    expect(setupSteps(emptyStatus()).every(step => !step.done)).toBe(true)
    const failed = { ...status, startVerification: { ...productionStatus().startVerification!, result: 'failed' as const } }
    expect(currentStep(failed)).toBe('verification')
  })

  it('berechnet Ausfalldauer und Sicherungsfrist', () => {
    expect(hoursSince('2026-12-17T09:30:00.000Z')).toBe(48)
    expect(formatDuration(49)).toBe('2 Tage 1 Std.')
    expect(formatDuration(1)).toBe('1 Stunde')
    expect(depBackupOverdue(null)).toBe(true)
    expect(depBackupOverdue('2026-12-01T00:00:00.000Z')).toBe(false)
    expect(depBackupOverdue('2026-08-01T00:00:00.000Z')).toBe(true)
  })
})

describe('Geführte Inbetriebnahme', () => {
  it('führt Schritt für Schritt bis zum bestätigten Produktivbetrieb', async () => {
    const memory = createStorage()
    const wrapper = await mountPanel(memory)
    expect(text(wrapper)).toContain('Inbetriebnahme offen')
    expect(text(wrapper)).not.toContain('Produktivbetrieb')

    await fillBusiness(wrapper)
    await wrapper.find('.business-form').trigger('submit')
    await flushPromises()
    expect(memory.storage.configure).toHaveBeenCalledWith({
      step: 'business',
      business: { name: 'Imbuss-Bude', address: 'Hauptplatz 1, 8010 Graz', taxNumber: '12-345/6789' },
      registerId: 'IMBISS-01',
    })

    await wrapper.find('.check-signer').trigger('click')
    await flushPromises()
    expect(wrapper.find('[aria-current="step"]').text()).toContain('AES-Schlüssel')

    await wrapper.find('.create-aes').trigger('click')
    await flushPromises()
    await wrapper.find('.create-start').trigger('click')
    await flushPromises()
    expect(wrapper.emitted('print')?.[0]?.[0]).toMatchObject({ kind: 'start', receiptNumber: 'B-1' })

    expect(text(wrapper)).toContain('Ab12Cd')
    expect(text(wrapper)).toContain('3d1c9a7f')
    expect(text(wrapper)).toContain('Frist: binnen einer Woche')
    const confirm = wrapper.find('.confirm-registration')
    expect(confirm.attributes('disabled')).toBeDefined()
    await wrapper.find('.confirm-signer').setValue(true)
    await wrapper.find('.confirm-register').setValue(true)
    await wrapper.find('.confirm-registration').trigger('submit')
    await flushPromises()
    expect(memory.storage.confirmRegistration).toHaveBeenCalledWith({ registeredOn: '2026-12-19', reference: '' })

    // Einrichtungszustand „Startbeleg prüfen“
    expect(wrapper.find('[aria-current="step"]').text()).toContain('Startbeleg prüfen')
    expect(text(wrapper)).toContain('BMF-Belegcheck-App')
    expect(text(wrapper)).toContain('Diese Kasse prüft nicht selbst online')
    await wrapper.find('.result-ok').trigger('click')
    await wrapper.find('.checked-by').setValue('Anna')
    await wrapper.find('.verification-form').trigger('submit')
    await flushPromises()

    expect(memory.storage.recordStartVerification).toHaveBeenCalledWith({
      receipt: 'start', receiptNumber: 'B-1', checkedOn: '2026-12-19', result: 'ok', checkedBy: 'Anna', note: '',
    })
    expect(wrapper.find('.fiscal-badge').text()).toBe('Produktivbetrieb')
    expect(wrapper.find('.export-dep').exists()).toBe(true)
    expect(wrapper.emitted('changed')?.length).toBe(6)
  })

  it('zeigt keinen Produktivbetrieb, solange das Backend ihn nicht bestätigt', async () => {
    const memory = createStorage({ ...productionStatus(), mode: 'setup', startVerification: null })
    memory.noProduction()
    const wrapper = await mountPanel(memory)
    await wrapper.find('.result-ok').trigger('click')
    await wrapper.find('.checked-by').setValue('Anna')
    await wrapper.find('.verification-form').trigger('submit')
    await flushPromises()
    expect(wrapper.find('.fiscal-badge').text()).toBe('Inbetriebnahme offen')
    expect(text(wrapper)).toContain('noch nicht bestätigt')
    expect(wrapper.find('.export-dep').exists()).toBe(false)
  })

  it('verlangt bei fehlgeschlagener Prüfung die Fehlermeldung und bleibt in der Einrichtung', async () => {
    const memory = createStorage({ ...productionStatus(), mode: 'setup', startVerification: null })
    const wrapper = await mountPanel(memory)
    await wrapper.find('.result-failed').trigger('click')
    await wrapper.find('.checked-by').setValue('Anna')
    expect(wrapper.find('.record-verification').attributes('disabled')).toBeDefined()
    await wrapper.find('.verification-note').setValue('Signatur ungültig')
    await wrapper.find('.verification-form').trigger('submit')
    await flushPromises()
    expect(text(wrapper)).toContain('§ 17 Abs. 4')
    expect(wrapper.find('.previous-failed').text()).toContain('Signatur ungültig')
    expect(wrapper.find('.fiscal-badge').text()).toBe('Inbetriebnahme offen')
  })

  it('lehnt ungültige Eingaben ab und behält Eingaben bei Fehlern', async () => {
    const memory = createStorage()
    const wrapper = await mountPanel(memory)
    await fillBusiness(wrapper, 'KASSE_1')
    await wrapper.find('.business-form').trigger('submit')
    await flushPromises()
    expect(text(wrapper)).toContain('kein Unterstrich')
    expect(memory.storage.configure).not.toHaveBeenCalled()

    await wrapper.find('.register-input').setValue('IMBISS-01')
    memory.fail.configure = new Error('Speicher gesperrt.')
    await wrapper.find('.business-form').trigger('submit')
    await flushPromises()
    expect(wrapper.find('.fiscal-error').text()).toBe('Speicher gesperrt.')
    expect((wrapper.find('.register-input').element as HTMLInputElement).value).toBe('IMBISS-01')
    expect((wrapper.findAll('.business-form input')[0]!.element as HTMLInputElement).value).toBe('Imbuss-Bude')

    delete memory.fail.configure
    await wrapper.find('.business-form').trigger('submit')
    await flushPromises()
    expect(memory.state.registerId).toBe('IMBISS-01')
  })

  it('meldet einen Fehler des Signaturgeräts', async () => {
    const memory = createStorage({ business: productionStatus().business!, registerId: 'IMBISS-01' })
    memory.signer(false)
    const wrapper = await mountPanel(memory)
    await wrapper.find('.check-signer').trigger('click')
    await flushPromises()
    expect(wrapper.find('.fiscal-error').text()).toBe('Keine Karte im Leser.')
    expect(wrapper.find('[aria-current="step"]').text()).toContain('Signaturgerät')
  })

  it('sperrt Mehrfachauslösung und wiederholt den Startbeleg mit derselben Vorgangs-ID', async () => {
    const base = productionStatus()
    const memory = createStorage({ business: base.business!, registerId: 'IMBISS-01', signer: base.signer!, aesChecksum: 'Ab12Cd' })
    let release!: () => void
    memory.pending.createStartReceipt = new Promise(resolve => { release = resolve })
    memory.fail.createStartReceipt = new Error('Kartenleser getrennt.')
    const wrapper = await mountPanel(memory)

    const button = wrapper.find('.create-start')
    await button.trigger('click')
    await button.trigger('click')
    await wrapper.vm.$nextTick()
    expect(wrapper.find('.create-start').attributes('disabled')).toBeDefined()
    expect(wrapper.emitted('busy')?.at(-1)).toEqual([true])
    release()
    await flushPromises()
    expect(memory.storage.createStartReceipt).toHaveBeenCalledTimes(1)
    expect(wrapper.find('.fiscal-error').text()).toBe('Kartenleser getrennt.')
    expect(wrapper.emitted('print')).toBeUndefined()

    delete memory.fail.createStartReceipt
    await wrapper.find('.create-start').trigger('click')
    await flushPromises()
    const calls = vi.mocked(memory.storage.createStartReceipt).mock.calls
    expect(calls.map(call => call[0])).toEqual(['req-1', 'req-1'])
    expect(wrapper.emitted('print')).toHaveLength(1)
  })

  it('zeigt bei nicht ladbarem Status nichts Produktives an', async () => {
    const memory = createStorage(productionStatus())
    memory.fail.status = new Error('Datenbank nicht erreichbar.')
    const wrapper = await mountPanel(memory)
    expect(wrapper.find('.fiscal-badge').text()).toBe('Status unbekannt')
    expect(text(wrapper)).toContain('Datenbank nicht erreichbar.')
    expect(wrapper.find('.export-dep').exists()).toBe(false)

    delete memory.fail.status
    await wrapper.find('.retry-status').trigger('click')
    await flushPromises()
    expect(wrapper.find('.fiscal-badge').text()).toBe('Produktivbetrieb')
  })

  it('zeigt den AES-Schlüssel nur auf Anfrage und nur kurz, ohne localStorage', async () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-12-19T10:00:00.000Z'))
    const setItem = vi.spyOn(Storage.prototype, 'setItem')
    const base = productionStatus()
    const memory = createStorage({
      business: base.business!, registerId: 'IMBISS-01', signer: base.signer!, aesChecksum: 'Ab12Cd', startReceipt: base.startReceipt!,
    })
    memory.storage.revealAesKey = vi.fn(async () => 'c2VjcmV0LWtleS1mb3ItdGVzdHM=')
    const wrapper = await mountPanel(memory)
    expect(text(wrapper)).not.toContain('c2VjcmV0')
    await wrapper.find('.reveal-key').trigger('click')
    await flushPromises()
    expect(wrapper.find('.aes-key').text()).toBe('c2VjcmV0LWtleS1mb3ItdGVzdHM=')
    vi.advanceTimersByTime(60_000)
    await wrapper.vm.$nextTick()
    expect(wrapper.find('.aes-key').exists()).toBe(false)
    expect(setItem).not.toHaveBeenCalled()
  })
})

describe('Laufender Betrieb', () => {
  it('erstellt Null-, Trainings-, Monats- und Jahresbeleg und meldet Druckwünsche', async () => {
    const memory = createStorage(productionStatus({ due: { monthly: '2026-11', annual: null } }))
    const wrapper = await mountPanel(memory)
    expect(text(wrapper)).toContain('Fällig für November 2026')

    for (const kind of ['zero', 'training', 'monthly'] as const) {
      await wrapper.find(`.special-${kind}`).trigger('click')
      await flushPromises()
    }
    expect(wrapper.emitted('print')?.map(([receipt]) => receipt.kind)).toEqual(['zero', 'training', 'monthly'])
    expect(text(wrapper)).not.toContain('Fällig für November 2026')

    await wrapper.find('.special-annual').trigger('click')
    await flushPromises()
    expect(text(wrapper)).toContain('Jahresbeleg B-4 prüfen')
    await wrapper.find('.annual-ok').trigger('click')
    await wrapper.find('.annual-by').setValue('Anna')
    await wrapper.find('.record-annual').trigger('submit')
    await flushPromises()
    expect(memory.storage.recordStartVerification).toHaveBeenLastCalledWith(expect.objectContaining({ receipt: 'annual', receiptNumber: 'B-4', result: 'ok' }))
    expect(text(wrapper)).not.toContain('Jahresbeleg B-4 prüfen')

    await wrapper.find('.reprint').trigger('click')
    expect(wrapper.emitted('print')?.at(-1)?.[0]).toMatchObject({ kind: 'annual' })
  })

  it('exportiert das DEP und zeigt das Prüfergebnis', async () => {
    const memory = createStorage(productionStatus({ lastDepExportAt: null }))
    const wrapper = await mountPanel(memory)
    expect(wrapper.find('.dep-overdue').exists()).toBe(true)
    await wrapper.find('.export-dep').trigger('click')
    await flushPromises()
    expect(wrapper.find('.dep-result').text()).toContain('Signaturkette lückenlos')
    expect(wrapper.find('.dep-overdue').exists()).toBe(false)

    vi.mocked(memory.storage.exportDep).mockResolvedValueOnce({ path: '/tmp/dep.json', receiptCount: 3, structureValid: true, chainValid: false, issues: ['Beleg B-2: Verkettung passt nicht.'] })
    await wrapper.find('.export-dep').trigger('click')
    await flushPromises()
    expect(wrapper.find('.dep-result').classes()).toContain('check--fail')
    expect(text(wrapper)).toContain('Beleg B-2: Verkettung passt nicht.')
    expect(wrapper.find('.fiscal-error').exists()).toBe(true)

    vi.mocked(memory.storage.exportDep).mockResolvedValueOnce(null)
    await wrapper.find('.export-dep').trigger('click')
    await flushPromises()
    expect(wrapper.find('.fiscal-notice').text()).toBe('Export abgebrochen.')
  })
})

describe('Signaturausfall', () => {
  it('erfasst den Ausfall, behält Belege und stellt mit Sammelbeleg wieder her', async () => {
    const memory = createStorage(productionStatus())
    const wrapper = await mountPanel(memory)
    expect(wrapper.find('.begin-outage').attributes('disabled')).toBeDefined()
    await wrapper.find('.outage-reason').setValue('Signaturkarte nicht lesbar')
    await wrapper.find('.confirm-outage').setValue(true)
    await wrapper.find('.begin-outage').trigger('submit')
    await flushPromises()

    expect(memory.storage.beginOutage).toHaveBeenCalledWith('req-1', 'Signaturkarte nicht lesbar')
    expect(wrapper.find('.fiscal-badge').text()).toBe('Signaturausfall')
    expect(text(wrapper)).toContain('Sicherheitseinrichtung ausgefallen')
    expect(text(wrapper)).toContain('Wenn die ganze Kasse ausfällt')

    // Belege während des Ausfalls werden markiert, nie mit Ersatzsignatur
    await wrapper.find('.special-zero').trigger('click')
    await flushPromises()
    expect(wrapper.emitted('print')?.[0]?.[0]).toMatchObject({ signatureFailed: true })
    expect(wrapper.find('.outage-count').text()).toBe('1')

    memory.signer(false)
    await wrapper.find('.recover').trigger('click')
    await flushPromises()
    expect(wrapper.find('.fiscal-error').text()).toBe('Signaturkarte antwortet nicht.')
    expect(text(wrapper)).toContain('Sicherheitseinrichtung ausgefallen')

    memory.signer(true)
    await wrapper.find('.recover').trigger('click')
    await flushPromises()
    const recoverIds = vi.mocked(memory.storage.recoverSigner).mock.calls.map(call => call[0])
    expect(new Set(recoverIds).size).toBe(1)
    expect(wrapper.emitted('print')?.at(-1)?.[0]).toMatchObject({ kind: 'collective', signatureFailed: false })
    expect(wrapper.find('.fiscal-badge').text()).toBe('Produktivbetrieb')
    expect(text(wrapper)).toContain('Sammelbeleg')
  })

  it('fordert nach 48 Stunden die Meldung in FinanzOnline', async () => {
    const memory = createStorage(productionStatus({
      outage: { since: '2026-12-17T08:00:00.000Z', reason: 'Kartenleser defekt', unsignedReceipts: 42, detected: true },
    }))
    const wrapper = await mountPanel(memory)
    expect(wrapper.find('.report-step').classes()).toContain('urgent')
    expect(text(wrapper)).toContain('Ausfall jetzt in FinanzOnline melden')
    expect(wrapper.find('.outage-duration').text()).toBe('2 Tage 2 Std.')
    expect(text(wrapper)).toContain('(von der Kasse erkannt)')
  })
})
