import { computed, onScopeDispose, reactive, ref, shallowRef } from 'vue'
import { createRequestId } from '../../domain/register'
import { viennaDate } from '../operations/operations'
import { errorText } from '../operations/useOperations'
import type {
  DepExportResult,
  FiscalReceipt,
  FiscalStatus,
  FiscalStorage,
  SpecialReceiptKind,
  VerificationInput,
} from './types'

/** So lange bleibt ein angezeigter AES-Schlüssel sichtbar. */
export const KEY_VISIBLE_MS = 60_000

export type FiscalHooks = {
  /** Nach jeder erfolgreichen Änderung im Backend. */
  changed: () => void
  /** Ein Beleg soll gedruckt werden. */
  print: (receipt: FiscalReceipt) => void
}

/**
 * Zustand des RKSV-Bereichs. Formulare liegen hier statt in den Teilkomponenten,
 * damit Eingaben bei Fehlern und beim Neuladen erhalten bleiben. Nichts davon
 * wird im Browser gespeichert.
 */
export function useFiscal(storage: FiscalStorage, hooks: FiscalHooks, generateId: () => string = createRequestId) {
  const status = shallowRef<FiscalStatus | null>(null)
  /** true, wenn der zuletzt geladene Status nach einem Vorgang nicht bestätigt werden konnte. */
  const stale = ref(false)
  const loadError = ref('')
  const busy = ref(false)
  const action = ref('')
  const error = ref('')
  const notice = ref('')
  const printed = shallowRef<FiscalReceipt | null>(null)
  const depResult = shallowRef<DepExportResult | null>(null)

  const forms = reactive({
    business: { name: '', address: '', taxNumber: '' },
    registerId: '',
    signerId: '',
    registration: { registeredOn: viennaDate(), reference: '', confirmSigner: false, confirmRegister: false },
    verification: { checkedOn: viennaDate(), result: '' as '' | 'ok' | 'failed', checkedBy: '', note: '' },
    annual: { checkedOn: viennaDate(), result: '' as '' | 'ok' | 'failed', checkedBy: '', note: '' },
    outageReason: '',
  })

  /** Vorgangs-IDs bleiben nach Fehlern erhalten, damit eine Wiederholung keinen zweiten Beleg erzeugt. */
  const attempts = new Map<string, string>()
  function requestId(key: string): string {
    let id = attempts.get(key)
    if (!id) {
      id = generateId()
      attempts.set(key, id)
    }
    return id
  }

  /** Nur vom Backend bestätigter Zustand darf den Produktivbetrieb anzeigen. */
  const production = computed(() => !stale.value && status.value?.mode === 'production')

  function prefill(next: FiscalStatus): void {
    if (next.business && !forms.business.name && !forms.business.address && !forms.business.taxNumber) {
      Object.assign(forms.business, next.business)
    }
    if (next.registerId && !forms.registerId) forms.registerId = next.registerId
    if (!forms.signerId) forms.signerId = next.signer?.optionId ?? next.signerOptions[0]?.id ?? ''
  }

  async function refresh(): Promise<boolean> {
    try {
      const next = await storage.status()
      status.value = next
      stale.value = false
      loadError.value = ''
      prefill(next)
      return true
    } catch (cause) {
      stale.value = true
      loadError.value = errorText(cause, 'RKSV-Status konnte nicht geladen werden.')
      return false
    }
  }

  async function init(): Promise<void> {
    if (busy.value) return
    busy.value = true
    action.value = 'load'
    try {
      await refresh()
    } finally {
      busy.value = false
      action.value = ''
    }
  }

  /**
   * Führt einen Vorgang genau einmal gleichzeitig aus und lädt danach immer
   * den Status neu, auch bei Fehlern (z. B. vom Backend erkannter Ausfall).
   */
  async function run<T>(name: string, task: () => Promise<T>, fallback: string): Promise<T | null> {
    if (busy.value) return null
    busy.value = true
    action.value = name
    error.value = notice.value = ''
    try {
      let result: T
      try {
        result = await task()
      } catch (cause) {
        error.value = errorText(cause, fallback)
        await refresh()
        return null
      }
      hooks.changed()
      await refresh()
      return result
    } finally {
      busy.value = false
      action.value = ''
    }
  }

  function receiptDone(key: string, receipt: FiscalReceipt, message: string): void {
    attempts.delete(key)
    printed.value = receipt
    notice.value = message
    hooks.print(receipt)
  }

  async function saveBusiness(): Promise<boolean> {
    const done = await run('business', () => storage.configure({
      step: 'business',
      business: {
        name: forms.business.name.trim(),
        address: forms.business.address.trim(),
        taxNumber: forms.business.taxNumber.trim().replace(/\s+/g, ''),
      },
      registerId: forms.registerId.trim(),
    }).then(() => true), 'Betriebsdaten konnten nicht gespeichert werden.')
    if (done) notice.value = 'Betriebsdaten und Kassen-ID gespeichert.'
    return !!done
  }

  async function checkSigner(): Promise<boolean> {
    const info = await run('signer', async () => {
      await storage.configure({ step: 'signer', signerId: forms.signerId })
      return storage.checkSigner()
    }, 'Signaturgerät konnte nicht geprüft werden.')
    if (!info) return false
    if (info.state !== 'ok') {
      error.value = info.message || 'Signaturgerät nicht bereit. Karte und Kartenleser prüfen.'
      return false
    }
    notice.value = 'Signaturgerät und Zertifikat geprüft.'
    return true
  }

  async function createAesKey(): Promise<boolean> {
    const done = await run('aes', () => storage.configure({ step: 'aes' }).then(() => true), 'AES-Schlüssel konnte nicht erzeugt werden.')
    if (done) notice.value = 'AES-Schlüssel erzeugt. Prüfwert für FinanzOnline notieren.'
    return !!done
  }

  async function createStartReceipt(): Promise<boolean> {
    const key = 'start'
    const receipt = await run('start', () => storage.createStartReceipt(requestId(key)), 'Startbeleg konnte nicht erstellt werden.')
    if (!receipt) return false
    receiptDone(key, receipt, `Startbeleg ${receipt.receiptNumber} erstellt und im DEP gespeichert.`)
    return true
  }

  async function confirmRegistration(): Promise<boolean> {
    const form = forms.registration
    if (!form.confirmSigner || !form.confirmRegister) return false
    const done = await run('registration', () => storage.confirmRegistration({
      registeredOn: form.registeredOn,
      reference: form.reference.trim(),
    }).then(() => true), 'Registrierung konnte nicht gespeichert werden.')
    if (done) notice.value = 'FinanzOnline-Registrierung dokumentiert.'
    return !!done
  }

  async function recordVerification(kind: 'start' | 'annual'): Promise<boolean> {
    const form = kind === 'start' ? forms.verification : forms.annual
    const receipt = kind === 'start' ? status.value?.startReceipt : status.value?.annualVerificationPending
    if (!receipt || !form.result) return false
    const input: VerificationInput = {
      receipt: kind,
      receiptNumber: receipt.receiptNumber,
      checkedOn: form.checkedOn,
      result: form.result,
      checkedBy: form.checkedBy.trim(),
      note: form.note.trim(),
    }
    const done = await run(`verify-${kind}`, () => storage.recordStartVerification(input).then(() => true), 'Prüfergebnis konnte nicht gespeichert werden.')
    if (!done) return false
    if (input.result === 'failed') {
      notice.value = 'Negatives Prüfergebnis protokolliert. Die Kasse gilt als Kasse mit ausgefallener Signatureinrichtung (§ 6 Abs. 4, § 17 Abs. 4).'
    } else if (kind === 'start') {
      notice.value = production.value
        ? 'Prüfergebnis protokolliert. Die Kasse ist im Produktivbetrieb.'
        : 'Prüfergebnis gespeichert, der Produktivbetrieb ist vom Kassensystem noch nicht bestätigt.'
    } else {
      notice.value = 'Prüfung des Jahresbelegs protokolliert.'
    }
    Object.assign(form, { result: '', note: '' })
    return true
  }

  async function createSpecialReceipt(kind: SpecialReceiptKind): Promise<boolean> {
    const key = `special-${kind}`
    const receipt = await run(key, () => storage.createSpecialReceipt(requestId(key), kind), 'Beleg konnte nicht erstellt werden.')
    if (!receipt) return false
    const warning = receipt.signatureFailed ? ' Achtung: ohne Signatur („Sicherheitseinrichtung ausgefallen“).' : ''
    receiptDone(key, receipt, `Beleg ${receipt.receiptNumber} erstellt.${warning}`)
    return true
  }

  async function exportDep(): Promise<boolean> {
    depResult.value = null
    const result = await run('dep', () => storage.exportDep(), 'DEP-Export fehlgeschlagen.')
    if (result === null) {
      if (!error.value) notice.value = 'Export abgebrochen.'
      return false
    }
    depResult.value = result
    if (!result.structureValid || !result.chainValid) {
      error.value = 'Das exportierte DEP hat die Prüfung nicht bestanden. Bitte die Hinweise beachten.'
      return false
    }
    notice.value = `DEP mit ${result.receiptCount} Belegen gespeichert und geprüft.`
    return true
  }

  async function beginOutage(): Promise<boolean> {
    const reason = forms.outageReason.trim()
    if (!reason) return false
    const key = `outage-${reason}`
    const done = await run('outage', () => storage.beginOutage(requestId(key), reason).then(() => true), 'Ausfall konnte nicht erfasst werden.')
    if (!done) return false
    attempts.delete(key)
    forms.outageReason = ''
    notice.value = 'Ausfall erfasst. Belege tragen jetzt den Hinweis „Sicherheitseinrichtung ausgefallen“.'
    return true
  }

  async function recoverSigner(): Promise<boolean> {
    const key = `recover-${status.value?.outage?.since ?? ''}`
    const receipt = await run('recover', () => storage.recoverSigner(requestId(key)), 'Signaturgerät weiterhin nicht verfügbar.')
    if (!receipt) return false
    receiptDone(key, receipt, `Signatur wiederhergestellt. Sammelbeleg ${receipt.receiptNumber} erstellt.`)
    return true
  }

  /** Angezeigter AES-Schlüssel; nur im Arbeitsspeicher und nur für kurze Zeit. */
  const revealedKey = ref('')
  let hideTimer: ReturnType<typeof setTimeout> | undefined
  function hideAesKey(): void {
    if (hideTimer) clearTimeout(hideTimer)
    hideTimer = undefined
    revealedKey.value = ''
  }
  async function revealAesKey(): Promise<boolean> {
    if (!storage.revealAesKey || busy.value) return false
    busy.value = true
    action.value = 'reveal'
    error.value = notice.value = ''
    try {
      revealedKey.value = await storage.revealAesKey()
      if (hideTimer) clearTimeout(hideTimer)
      hideTimer = setTimeout(hideAesKey, KEY_VISIBLE_MS)
      return true
    } catch (cause) {
      error.value = errorText(cause, 'AES-Schlüssel konnte nicht angezeigt werden.')
      return false
    } finally {
      busy.value = false
      action.value = ''
    }
  }
  onScopeDispose(hideAesKey)

  return {
    revealedKey,
    revealAesKey,
    hideAesKey,
    status,
    stale,
    loadError,
    busy,
    action,
    error,
    notice,
    printed,
    depResult,
    forms,
    production,
    init,
    refresh,
    saveBusiness,
    checkSigner,
    createAesKey,
    createStartReceipt,
    confirmRegistration,
    recordVerification,
    createSpecialReceipt,
    exportDep,
    beginOutage,
    recoverSigner,
  }
}

export type Fiscal = ReturnType<typeof useFiscal>
