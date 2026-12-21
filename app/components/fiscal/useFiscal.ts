import { computed, onScopeDispose, reactive, ref, shallowRef } from 'vue'
import { createRequestId } from '../../domain/register'
import { viennaDate } from '../operations/operations'
import { errorText } from '../operations/useOperations'
import { isCardPin } from './fiscal'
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

  function applyBusiness(next: FiscalStatus): void {
    if (next.business) Object.assign(forms.business, next.business)
    forms.registerId = next.registerId ?? ''
  }

  function prefill(next: FiscalStatus): void {
    // Nach dem Startbeleg sind Betriebsdaten, Kassen-ID und Signaturgerät festgeschrieben:
    // Formulare zeigen dann immer den vom Backend bestätigten Stand.
    if (next.startReceipt) {
      applyBusiness(next)
      if (next.signer) forms.signerId = next.signer.optionId
      return
    }
    if (next.business && !forms.business.name && !forms.business.address && !forms.business.taxNumber) {
      Object.assign(forms.business, next.business)
    }
    if (next.registerId && !forms.registerId) forms.registerId = next.registerId
    if (!forms.signerId) forms.signerId = next.signer?.optionId ?? next.signerOptions[0]?.id ?? ''
  }

  /**
   * true, wenn die angezeigten Betriebsdaten vom gespeicherten Stand abweichen.
   * Solange das so ist, darf die Einrichtung nicht weitergehen: Der Startbeleg
   * würde sonst eine andere Kassen-ID festschreiben als angezeigt.
   */
  const businessDirty = computed(() => {
    const saved = status.value
    if (!saved?.business || saved.startReceipt) return false
    const tax = forms.business.taxNumber.trim().replace(/\s+/g, '')
    return forms.business.name.trim() !== saved.business.name
      || forms.business.address.trim() !== saved.business.address
      || tax !== saved.business.taxNumber
      || forms.registerId.trim() !== (saved.registerId ?? '')
  })

  /** Verwirft ungespeicherte Änderungen der Betriebsdaten. */
  function discardBusiness(): void {
    if (status.value) applyBusiness(status.value)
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

  /** Nennt nach der PIN-Prüfung den nächsten Schritt laut bestätigtem Status. */
  function nextAfterPin(): string {
    const current = status.value
    if (!current || stale.value) return ' Status bitte neu laden.'
    if (current.outage) return ' Jetzt die Signatur wiederherstellen und den Sammelbeleg erstellen.'
    if (current.mode !== 'setup') return ' Die Kasse kann wieder signieren.'
    const signer = current.signer
    if (!current.startReceipt && (signer?.state !== 'ok' || !signer.certificateSerial)) {
      return ' Als Nächstes unten „Signaturgerät prüfen“ tippen.'
    }
    return ' Die Einrichtung geht beim offenen Schritt weiter.'
  }

  /**
   * Prüft und speichert die Karten-PIN. Die PIN kommt nur als Argument herein
   * und wird weder in `forms` noch sonst im Zustand abgelegt. Meldungen des
   * Backends werden verworfen, falls sie die Eingabe enthalten sollten.
   */
  async function saveCardPin(pin: string): Promise<boolean> {
    if (!isCardPin(pin)) {
      error.value = 'Die Karten-PIN besteht aus genau 4 oder 6 Ziffern.'
      return false
    }
    const fallback = 'Karten-PIN konnte nicht geprüft werden. Karte und Kartenleser prüfen.'
    const saved = await run('card-pin', async () => {
      try {
        return await storage.saveCardPin(pin)
      } catch (cause) {
        const message = errorText(cause, fallback)
        throw message.includes(pin) ? fallback : message
      }
    }, fallback)
    if (!saved) return false
    if (!saved.configured) {
      error.value = fallback
      return false
    }
    const stored = saved.sessionOnly
      ? 'Karten-PIN geprüft. Kein sicherer Speicher verfügbar: Die PIN gilt nur bis zum Neustart der Kasse.'
      : 'Karten-PIN geprüft und sicher im Betriebssystem gespeichert.'
    notice.value = stored + nextAfterPin()
    return true
  }

  async function createAesKey(): Promise<boolean> {
    const done = await run('aes', () => storage.configure({ step: 'aes' }).then(() => true), 'AES-Schlüssel konnte nicht erzeugt werden.')
    if (done) notice.value = 'AES-Schlüssel erzeugt. Prüfwert für FinanzOnline notieren.'
    return !!done
  }

  async function createStartReceipt(): Promise<boolean> {
    if (businessDirty.value) {
      error.value = 'Betriebsdaten wurden geändert, aber nicht gespeichert. Bitte zuerst speichern oder verwerfen.'
      return false
    }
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
    if (input.result === 'failed' && kind === 'start') {
      error.value = 'Negatives Prüfergebnis des Startbelegs protokolliert. Verkäufe bleiben gesperrt. '
        + 'Ursache klären (z. B. Registrierungsdaten in FinanzOnline, Zertifikat, AES-Schlüssel) und den Startbeleg erneut prüfen.'
    } else if (input.result === 'failed') {
      error.value = status.value?.outage
        ? 'Negatives Prüfergebnis des Jahresbelegs protokolliert. Die Kasse befindet sich jetzt im Signaturausfall (§ 8 Abs. 3, § 17 Abs. 4). Bitte die Ausfallhinweise oben befolgen.'
        : 'Negatives Prüfergebnis des Jahresbelegs protokolliert. Der Ausfallstatus ist vom Kassensystem nicht bestätigt. Bitte Status neu laden.'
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
    if (status.value?.outage && kind !== 'training') {
      error.value = 'Während des Signaturausfalls nicht möglich. Bitte zuerst die Signatur wiederherstellen.'
      return false
    }
    const key = `special-${kind}`
    const receipt = await run(key, () => storage.createSpecialReceipt(requestId(key), kind), 'Beleg konnte nicht erstellt werden.')
    if (!receipt) return false
    const warning = receipt.signatureFailed ? ' Achtung: ohne Signatur („Sicherheitseinrichtung ausgefallen“).' : ''
    receiptDone(key, receipt, `Beleg ${receipt.receiptNumber} erstellt.${warning}`)
    return true
  }

  async function closeRegister(confirmId: string) {
    const close = storage.closeRegister
    const current = status.value
    if (!close || !current?.registerId || confirmId !== current.registerId || current.mode !== 'production' || current.outage) return
    const key = 'closing-' + confirmId
    const receipt = await run(key, () => close(requestId(key), confirmId), 'Schlussbeleg konnte nicht erstellt werden.')
    if (receipt) receiptDone(key, receipt, 'Kasse außer Betrieb. Schlussbeleg drucken und aufbewahren. Außerbetriebnahme in FinanzOnline melden.')
  }

  async function replaceAnnual() {
    const replace = storage.replaceAnnual
    const current = status.value
    const original = current?.annualVerificationPending?.receiptNumber
    if (!replace || !original || current?.outage || current?.annualVerification?.result !== 'failed'
      || current.annualVerification.receiptNumber !== original) return
    const key = 'replace-' + original
    const receipt = await run(key, () => replace(requestId(key), original), 'Ersatzbeleg konnte nicht erstellt werden.')
    if (receipt) {
      Object.assign(forms.annual, { checkedOn: viennaDate(), result: '', note: '' })
      receiptDone(key, receipt, 'Ersatzbeleg erstellt. Diesen Beleg prüfen und das neue Ergebnis protokollieren.')
    }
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
    businessDirty,
    discardBusiness,
    production,
    init,
    refresh,
    saveBusiness,
    checkSigner,
    saveCardPin,
    createAesKey,
    createStartReceipt,
    confirmRegistration,
    recordVerification,
    createSpecialReceipt,
    closeRegister,
    replaceAnnual,
    exportDep,
    beginOutage,
    recoverSigner,
  }
}

export type Fiscal = ReturnType<typeof useFiscal>
