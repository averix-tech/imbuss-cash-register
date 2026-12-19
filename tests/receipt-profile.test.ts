// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils'
import { afterEach, expect, it, vi } from 'vitest'
import OperationsDialog from '../app/components/operations/OperationsDialog.vue'
import type { OperationsStorage } from '../app/components/operations/types'
import type { ReceiptBusiness } from '../app/components/receipts/receipt'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

const saved: ReceiptBusiness = { name: 'Imbuss-Bude am Markt', address: 'Marktplatz 1, 1010 Wien', registerId: 'K1' }

/** Steuerbares Versprechen, um Zwischenzustände (Laden, Speichern) zu prüfen. */
function deferred<T>() {
  let resolve!: (value: T) => void
  let reject!: (reason: unknown) => void
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej })
  return { promise, resolve, reject }
}

function storage(overrides: Partial<OperationsStorage> = {}) {
  return {
    getShift: vi.fn(async () => null),
    listShifts: vi.fn(async () => []),
    openShift: vi.fn(),
    cashMovement: vi.fn(),
    closeShift: vi.fn(),
    dailyReport: vi.fn(),
    exportCsv: vi.fn(),
    business: vi.fn(async () => ({ ...saved })),
    saveBusiness: vi.fn(async () => {}),
    ...overrides,
  } satisfies OperationsStorage
}

async function openProfile(store: OperationsStorage) {
  const wrapper = mount(OperationsDialog, { props: { storage: store }, attachTo: document.body })
  await flushPromises()
  await wrapper.get('#ops-tab-business').trigger('click')
  await flushPromises()
  return wrapper
}

function fields(wrapper: ReturnType<typeof mount>) {
  const [name, address, registerId] = wrapper.findAll('form.profile input')
  return { name: name!, address: address!, registerId: registerId! }
}

it('zeigt den Belegkopf nur mit Lese- und Schreibzugriff und lädt ihn erst beim Öffnen des Bereichs', async () => {
  const withoutSave = mount(OperationsDialog, { props: { storage: storage({ saveBusiness: undefined }) } })
  await flushPromises()
  expect(withoutSave.find('#ops-tab-business').exists()).toBe(false)

  const store = storage()
  const wrapper = mount(OperationsDialog, { props: { storage: store } })
  await flushPromises()
  expect(store.business).not.toHaveBeenCalled()
  await wrapper.get('#ops-tab-business').trigger('click')
  await flushPromises()
  expect(store.business).toHaveBeenCalledTimes(1)

  const { name, address, registerId } = fields(wrapper)
  expect((name.element as HTMLInputElement).value).toBe(saved.name)
  expect((address.element as HTMLInputElement).value).toBe(saved.address)
  expect((registerId.element as HTMLInputElement).value).toBe(saved.registerId)
  expect(wrapper.get('form.profile button[type="submit"]').attributes('disabled')).toBeUndefined()

  // Beim erneuten Öffnen wird der bereits geladene Stand nicht überschrieben.
  await name.setValue('Neuer Name')
  await wrapper.get('#ops-tab-shift').trigger('click')
  await wrapper.get('#ops-tab-business').trigger('click')
  await flushPromises()
  expect(store.business).toHaveBeenCalledTimes(1)
  expect((fields(wrapper).name.element as HTMLInputElement).value).toBe('Neuer Name')
})

it('sperrt Felder, Bereiche und Schließen während des Ladens', async () => {
  const load = deferred<ReceiptBusiness>()
  const store = storage({ business: vi.fn(() => load.promise) })
  const wrapper = mount(OperationsDialog, { props: { storage: store } })
  await flushPromises()
  await wrapper.get('#ops-tab-business').trigger('click')

  expect(wrapper.get('.ops-dialog').attributes('aria-busy')).toBe('true')
  for (const input of wrapper.findAll('form.profile input')) expect(input.attributes('disabled')).toBeDefined()
  expect(wrapper.get('form.profile button[type="submit"]').attributes('disabled')).toBeDefined()
  expect(wrapper.get('#ops-tab-shift').attributes('disabled')).toBeDefined()
  await wrapper.get('.ops-actions .secondary-button').trigger('click')
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
  expect(wrapper.emitted('close')).toBeUndefined()

  load.resolve({ ...saved })
  await flushPromises()
  expect(wrapper.get('.ops-dialog').attributes('aria-busy')).toBe('false')
  expect(fields(wrapper).name.attributes('disabled')).toBeUndefined()
})

it('kennzeichnet Pflichtfelder mit Längengrenzen und speichert getrimmte Werte', async () => {
  const store = storage()
  const wrapper = await openProfile(store)
  const { name, address, registerId } = fields(wrapper)
  for (const [input, max] of [[name, '80'], [address, '160'], [registerId, '30']] as const) {
    expect(input.attributes('required')).toBeDefined()
    expect(input.attributes('maxlength')).toBe(max)
  }

  await name.setValue('  Würstelstand Nord  ')
  await address.setValue(' Hauptplatz 2, 8010 Graz ')
  await registerId.setValue(' K2 ')
  await wrapper.get('form.profile').trigger('submit')
  await flushPromises()

  expect(store.saveBusiness).toHaveBeenCalledExactlyOnceWith({
    name: 'Würstelstand Nord', address: 'Hauptplatz 2, 8010 Graz', registerId: 'K2',
  })
  expect(wrapper.get('.ops-notice').text()).toBe('Belegkopf für neue Belege gespeichert.')
  expect(wrapper.emitted('changed')).toHaveLength(1)
})

it('blockiert ein leeres Pflichtfeld über die Formularprüfung', async () => {
  const store = storage()
  const wrapper = await openProfile(store)
  const { name } = fields(wrapper)
  await name.setValue('')
  const form = wrapper.get('form.profile').element as HTMLFormElement
  expect(form.checkValidity()).toBe(false)
  expect((name.element as HTMLInputElement).validity.valueMissing).toBe(true)
  // Ein Tipp auf „Speichern“ löst bei ungültigem Formular kein Absenden aus.
  await wrapper.get('form.profile button[type="submit"]').trigger('click')
  await flushPromises()
  expect(store.saveBusiness).not.toHaveBeenCalled()
  expect(wrapper.emitted('changed')).toBeUndefined()
})

it('speichert bei Doppeltipp nur einmal und sperrt das Formular bis zur Antwort', async () => {
  const save = deferred<void>()
  const store = storage({ saveBusiness: vi.fn(() => save.promise) })
  const wrapper = await openProfile(store)
  const form = wrapper.get('form.profile')

  await form.trigger('submit')
  await form.trigger('submit')
  expect(store.saveBusiness).toHaveBeenCalledTimes(1)
  expect(wrapper.get('form.profile button[type="submit"]').attributes('disabled')).toBeDefined()
  expect(fields(wrapper).name.attributes('disabled')).toBeDefined()
  await wrapper.get('.ops-actions .secondary-button').trigger('click')
  expect(wrapper.emitted('close')).toBeUndefined()
  expect(wrapper.emitted('changed')).toBeUndefined()

  save.resolve()
  await flushPromises()
  expect(wrapper.emitted('changed')).toHaveLength(1)
  expect(wrapper.get('form.profile button[type="submit"]').attributes('disabled')).toBeUndefined()
})

it('zeigt Speicherfehler, behält die Eingaben und erlaubt eine Wiederholung', async () => {
  const store = storage({
    saveBusiness: vi.fn()
      .mockRejectedValueOnce('Betriebsname darf höchstens 80 Zeichen lang sein.')
      .mockRejectedValueOnce(new Error(''))
      .mockResolvedValue(undefined),
  })
  const wrapper = await openProfile(store)
  await fields(wrapper).name.setValue('Stand Süd')

  await wrapper.get('form.profile').trigger('submit')
  await flushPromises()
  expect(wrapper.get('.ops-error').text()).toBe('Betriebsname darf höchstens 80 Zeichen lang sein.')
  expect(wrapper.get('.ops-error').attributes('role')).toBe('alert')
  expect(wrapper.find('.ops-notice').exists()).toBe(false)
  expect(wrapper.emitted('changed')).toBeUndefined()
  expect((fields(wrapper).name.element as HTMLInputElement).value).toBe('Stand Süd')

  await wrapper.get('form.profile').trigger('submit')
  await flushPromises()
  expect(wrapper.get('.ops-error').text()).toBe('Belegkopf konnte nicht gespeichert werden.')

  await wrapper.get('form.profile').trigger('submit')
  await flushPromises()
  expect(wrapper.find('.ops-error').exists()).toBe(false)
  expect(wrapper.get('.ops-notice').text()).toContain('gespeichert')
  expect(store.saveBusiness).toHaveBeenLastCalledWith({ ...saved, name: 'Stand Süd' })
  expect(wrapper.emitted('changed')).toHaveLength(1)
})

it('zeigt Ladefehler, speichert nichts und lädt beim erneuten Öffnen erneut', async () => {
  const store = storage({
    business: vi.fn()
      .mockRejectedValueOnce(new Error('Datenbank gesperrt'))
      .mockResolvedValue({ ...saved }),
  })
  const wrapper = await openProfile(store)

  expect(wrapper.get('.ops-error').text()).toBe('Datenbank gesperrt')
  expect(fields(wrapper).name.attributes('disabled')).toBeDefined()
  expect(wrapper.get('form.profile button[type="submit"]').attributes('disabled')).toBeDefined()
  await wrapper.get('form.profile').trigger('submit')
  await flushPromises()
  expect(store.saveBusiness).not.toHaveBeenCalled()

  await wrapper.get('#ops-tab-shift').trigger('click')
  await wrapper.get('#ops-tab-business').trigger('click')
  await flushPromises()
  expect(store.business).toHaveBeenCalledTimes(2)
  expect((fields(wrapper).name.element as HTMLInputElement).value).toBe(saved.name)
  expect(fields(wrapper).name.attributes('disabled')).toBeUndefined()
})
