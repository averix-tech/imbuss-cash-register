<script setup lang="ts">
import {
  Building2,
  CircleCheck,
  CircleDashed,
  CreditCard,
  Eye,
  EyeOff,
  KeyRound,
  Landmark,
  Printer,
  ReceiptText,
  RefreshCw,
  ScanQrCode,
  TriangleAlert,
} from '@lucide/vue'
import { computed, nextTick, ref, watch } from 'vue'
import { viennaDate } from '../operations/operations'
import CardPinForm from './CardPinForm.vue'
import {
  businessErrors,
  checkDateError,
  currentStep,
  cardPinMissing,
  formatIsoDate,
  formatViennaDateTime,
  needsCardPin,
  registrationDeadline,
  setupSteps,
  type SetupStepId,
} from './fiscal'
import type { FiscalReceipt, FiscalStatus } from './types'
import type { Fiscal } from './useFiscal'

const props = defineProps<{ fiscal: Fiscal, status: FiscalStatus, canReveal: boolean }>()
const emit = defineEmits<{ print: [receipt: FiscalReceipt] }>()

const { forms, busy, action, businessDirty } = props.fiscal

const ICONS = {
  business: Building2,
  signer: CreditCard,
  aes: KeyRound,
  start: ReceiptText,
  registration: Landmark,
  verification: ScanQrCode,
} as const

const steps = computed(() => setupSteps(props.status))
const open = computed(() => currentStep(props.status))
const selected = ref<SetupStepId>(open.value ?? 'verification')

// Nach jedem bestätigten Schritt springt die Führung zum nächsten offenen Schritt.
watch(open, (next) => {
  if (next) selected.value = next
})
watch(selected, () => props.fiscal.hideAesKey())

function reachable(id: SetupStepId): boolean {
  // Ungespeicherte Betriebsdaten halten die Führung im ersten Schritt fest.
  if (businessDirty.value && id !== 'business') return false
  const index = steps.value.findIndex(step => step.id === id)
  return steps.value.slice(0, index).every(step => step.done)
}

function choose(id: SetupStepId): void {
  if (busy.value || !reachable(id)) return
  selected.value = id
}

/** Nach dem Startbeleg sind Kassen-ID, Signaturgerät und Schlüssel festgeschrieben. */
const locked = computed(() => !!props.status.startReceipt)

const submitted = ref(false)
const errors = computed(() => businessErrors(forms.business, forms.registerId))
const businessValid = computed(() => Object.values(errors.value).every(entry => entry === null))
async function saveBusiness(): Promise<void> {
  submitted.value = true
  if (!businessValid.value || locked.value) return
  if (await props.fiscal.saveBusiness()) submitted.value = false
}

const selectedSigner = computed(() => props.status.signerOptions.find(option => option.id === forms.signerId))
/** Nach dem Startbeleg zählt die registrierte Karte, sonst die Auswahl. */
const pinSigner = computed(() => needsCardPin(locked.value ? props.status.signer?.optionId : forms.signerId))
/** Registrierte Karte vorhanden, aber nach einem Neustart fehlt die PIN. */
const pinReentry = computed(() => cardPinMissing(props.status) && (locked.value || props.status.signer?.state === 'ok'))

/**
 * Nach erfolgreicher PIN-Prüfung die nächste Aktion sichtbar machen. Springt
 * die Führung zu einem anderen Schritt, übernimmt das der Watcher auf `open`.
 */
const checkButton = ref<HTMLButtonElement>()
async function pinSaved(): Promise<void> {
  await nextTick()
  if (selected.value !== 'signer' || !checkButton.value || checkButton.value.disabled) return
  checkButton.value.scrollIntoView?.({ block: 'nearest', behavior: 'smooth' })
  checkButton.value.focus({ preventScroll: true })
}
const signerExpired = computed(() => {
  const until = props.status.signer?.validUntil
  return !!until && Date.parse(until) < Date.now()
})

const today = viennaDate()
const startDate = computed(() => props.status.startReceipt ? viennaDate(new Date(props.status.startReceipt.createdAt)) : null)
const deadline = computed(() => props.status.startReceipt ? registrationDeadline(props.status.startReceipt.createdAt) : null)
const registrationDateError = computed(() => checkDateError(forms.registration.registeredOn, startDate.value, today))
const registrationReady = computed(() =>
  !registrationDateError.value && forms.registration.confirmSigner && forms.registration.confirmRegister,
)

const verification = forms.verification
const verificationDateError = computed(() =>
  checkDateError(verification.checkedOn, props.status.registration?.registeredOn ?? startDate.value, today),
)
const verificationReady = computed(() =>
  !verificationDateError.value
  && !!verification.result
  && !!verification.checkedBy.trim()
  && (verification.result === 'ok' || !!verification.note.trim()),
)
const allDone = computed(() => steps.value.every(step => step.done))
</script>

<template>
  <div class="setup">
    <ol class="stepper" aria-label="Schritte der Inbetriebnahme">
      <li v-for="(step, index) in steps" :key="step.id">
        <button
          type="button"
          class="step"
          :class="{ 'step--done': step.done, 'step--open': step.id === open }"
          :aria-current="selected === step.id ? 'step' : undefined"
          :disabled="(busy && selected !== step.id) || !reachable(step.id)"
          @click="choose(step.id)"
        >
          <CircleCheck v-if="step.done" :size="20" class="step-icon step-icon--done" aria-hidden="true" />
          <CircleDashed v-else :size="20" class="step-icon" aria-hidden="true" />
          <span>
            <small>Schritt {{ index + 1 }}{{ step.done ? ' · erledigt' : step.id === open ? ' · offen' : '' }}</small>
            {{ step.title }}
          </span>
        </button>
      </li>
    </ol>

    <section class="card step-card" :aria-labelledby="`fiscal-step-${selected}`">
      <h3 :id="`fiscal-step-${selected}`">
        <component :is="ICONS[selected]" :size="20" aria-hidden="true" />
        {{ steps.find(step => step.id === selected)?.title }}
      </h3>

      <!-- 1 Betriebsdaten & Kassen-ID -->
      <form v-if="selected === 'business'" class="step-form business-form" novalidate @submit.prevent="saveBusiness">
        <p class="muted">Diese Daten stehen auf jedem Beleg und werden für FinanzOnline benötigt.</p>
        <div class="form-grid">
          <label class="field">Betriebsname
            <input v-model="forms.business.name" maxlength="80" autocomplete="organization" :disabled="busy || locked" :aria-invalid="submitted && !!errors.name">
            <span v-if="submitted && errors.name" class="field-error">{{ errors.name }}</span>
          </label>
          <label class="field">Steuernummer oder UID
            <input v-model="forms.business.taxNumber" class="tax-input" maxlength="20" placeholder="12-345/6789" :disabled="busy || locked" :aria-invalid="submitted && !!errors.taxNumber">
            <span v-if="submitted && errors.taxNumber" class="field-error">{{ errors.taxNumber }}</span>
          </label>
          <label class="field wide">Anschrift
            <input v-model="forms.business.address" maxlength="160" autocomplete="street-address" :disabled="busy || locked" :aria-invalid="submitted && !!errors.address">
            <span v-if="submitted && errors.address" class="field-error">{{ errors.address }}</span>
          </label>
          <label class="field wide">Kassen-ID (Kassenidentifikationsnummer)
            <input v-model="forms.registerId" class="register-input" maxlength="40" placeholder="z. B. IMBISS-01" :disabled="busy || locked" :aria-invalid="submitted && !!errors.registerId">
            <span v-if="submitted && errors.registerId" class="field-error">{{ errors.registerId }}</span>
            <span v-else class="hint">Muss je Unternehmen eindeutig sein und ändert sich nach dem Startbeleg nicht mehr.</span>
          </label>
        </div>
        <p v-if="locked" class="warning"><TriangleAlert :size="17" aria-hidden="true" /> Nach dem Startbeleg nicht mehr änderbar. Angezeigt wird der gespeicherte Stand.</p>
        <p v-else-if="businessDirty" class="warning unsaved-business" role="status">
          <TriangleAlert :size="17" aria-hidden="true" /> Ungespeicherte Änderungen. Erst speichern oder verwerfen, dann geht es weiter.
        </p>
        <div v-if="!locked" class="actions">
          <button v-if="businessDirty" type="button" class="secondary-button discard-business" :disabled="busy" @click="fiscal.discardBusiness">
            Änderungen verwerfen
          </button>
          <button type="submit" class="primary-button save-business" :disabled="busy">
            {{ action === 'business' ? 'Wird gespeichert …' : 'Speichern und weiter' }}
          </button>
        </div>
      </form>

      <!-- 2 Signaturgerät & Zertifikat -->
      <div v-else-if="selected === 'signer'" class="step-form">
        <p class="muted">Die Kasse signiert jeden Beleg mit einer registrierten Signaturerstellungseinheit.</p>
        <p v-if="!status.signerOptions.length" class="banner banner--error inline" role="alert">
          Kein unterstütztes Signaturgerät gefunden. Kartenleser anschließen und Status neu laden.
        </p>
        <div v-else class="option-list" role="radiogroup" aria-label="Signaturgerät">
          <button
            v-for="option in status.signerOptions"
            :key="option.id"
            type="button"
            role="radio"
            class="kind-button signer-option"
            :aria-checked="forms.signerId === option.id"
            :disabled="busy || locked"
            @click="forms.signerId = option.id"
          >
            <CreditCard :size="22" aria-hidden="true" />
            <span>
              <strong>{{ option.label }}</strong>
              <small>{{ option.offline ? 'Signiert ohne Internet' : 'Braucht Internet zum Signieren' }}{{ option.hint ? ` · ${option.hint}` : '' }}</small>
            </span>
          </button>
        </div>
        <p v-if="selectedSigner && !selectedSigner.offline" class="warning">
          <TriangleAlert :size="17" aria-hidden="true" /> Ohne Netz kann dieses Gerät nicht signieren. Jeder Netzausfall wird dann zum Signaturausfall.
        </p>
        <p v-if="pinReentry" class="warning pin-reentry" role="status">
          <TriangleAlert :size="17" aria-hidden="true" />
          Die Karten-PIN fehlt, zum Beispiel nach einem Neustart. Ohne PIN kann die Kasse nicht signieren.
          Die registrierte Karte bleibt unverändert, nur die PIN wird erneut eingegeben.
        </p>
        <CardPinForm v-if="pinSigner" :fiscal="fiscal" :card-pin="status.cardPin" @saved="pinSaved" />
        <dl v-if="status.signer && status.signer.state !== 'unchecked'" class="facts signer-facts">
          <div v-if="pinReentry"><dt>Zustand</dt><dd class="neg">Karten-PIN fehlt</dd></div>
          <div v-else><dt>Zustand</dt><dd :class="status.signer.state === 'ok' ? 'pos' : 'neg'">{{ status.signer.state === 'ok' ? 'Bereit' : 'Fehler' }}</dd></div>
          <div v-if="status.signer.certificateSerial"><dt>Zertifikat-Seriennummer (hex)</dt><dd class="mono">{{ status.signer.certificateSerial }}</dd></div>
          <div v-if="status.signer.issuer"><dt>Aussteller</dt><dd>{{ status.signer.issuer }}</dd></div>
          <div v-if="status.signer.validUntil"><dt>Gültig bis</dt><dd :class="{ neg: signerExpired }">{{ formatViennaDateTime(status.signer.validUntil) }}</dd></div>
          <div v-if="status.signer.message"><dt>Meldung</dt><dd class="neg">{{ status.signer.message }}</dd></div>
        </dl>
        <p v-if="signerExpired" class="field-error" role="alert">Das Zertifikat ist abgelaufen. Bitte eine gültige Signaturkarte verwenden.</p>
        <div v-if="!locked" class="actions">
          <button ref="checkButton" type="button" class="primary-button check-signer" :disabled="busy || !forms.signerId || (pinSigner && !status.cardPin.configured)" @click="fiscal.checkSigner">
            <RefreshCw :size="18" aria-hidden="true" /> {{ action === 'signer' ? 'Wird geprüft …' : 'Signaturgerät prüfen' }}
          </button>
        </div>
      </div>

      <!-- 3 AES-Schlüssel & Prüfwert -->
      <div v-else-if="selected === 'aes'" class="step-form">
        <p class="muted">
          Der AES-256-Schlüssel verschlüsselt den Umsatzzähler auf jedem Beleg. Er wird im Kassensystem erzeugt
          und in der lokalen Kassendatenbank gespeichert. Sichern Sie den Schlüssel getrennt und schützen Sie auch die Backups.
        </p>
        <dl v-if="status.aesChecksum" class="facts">
          <div><dt>Prüfwert</dt><dd class="mono aes-checksum">{{ status.aesChecksum }}</dd></div>
        </dl>
        <div v-else class="actions">
          <button type="button" class="primary-button create-aes" :disabled="busy" @click="fiscal.createAesKey">
            <KeyRound :size="18" aria-hidden="true" /> {{ action === 'aes' ? 'Wird erzeugt …' : 'AES-Schlüssel erzeugen' }}
          </button>
        </div>
      </div>

      <!-- 4 Startbeleg -->
      <div v-else-if="selected === 'start'" class="step-form">
        <p class="muted">
          Der Startbeleg ist der erste signierte Beleg über 0,00 €. Er enthält die Kassen-ID und wird gedruckt und
          mit dem Prüfprotokoll aufbewahrt. Zuerst die Demoschicht abschließen. Ab diesem Schritt sind die Betriebsdaten festgeschrieben und Verkäufe bis zur positiven Prüfung gesperrt.
        </p>
        <template v-if="status.startReceipt">
          <dl class="facts">
            <div><dt>Belegnummer</dt><dd class="start-number">{{ status.startReceipt.receiptNumber }}</dd></div>
            <div><dt>Erstellt</dt><dd>{{ formatViennaDateTime(status.startReceipt.createdAt) }}</dd></div>
          </dl>
          <div class="actions">
            <button type="button" class="secondary-button reprint-start" :disabled="busy" @click="emit('print', status.startReceipt)">
              <Printer :size="18" aria-hidden="true" /> Startbeleg erneut drucken
            </button>
          </div>
        </template>
        <div v-else class="actions">
          <button type="button" class="primary-button create-start" :disabled="busy" @click="fiscal.createStartReceipt">
            <ReceiptText :size="18" aria-hidden="true" /> {{ action === 'start' ? 'Wird signiert …' : 'Startbeleg erstellen und drucken' }}
          </button>
        </div>
      </div>

      <!-- 5 FinanzOnline -->
      <div v-else-if="selected === 'registration' && status.registration" class="step-form registration-done">
        <p class="check check--ok">
          <CircleCheck :size="18" aria-hidden="true" /> Registrierung in FinanzOnline dokumentiert. Die Angaben sind schreibgeschützt.
        </p>
        <dl class="facts">
          <div><dt>Registriert am</dt><dd class="registered-on">{{ formatIsoDate(status.registration.registeredOn) }}</dd></div>
          <div><dt>Referenz aus FinanzOnline</dt><dd class="registration-reference">{{ status.registration.reference || 'keine angegeben' }}</dd></div>
          <div><dt>Dokumentiert</dt><dd>{{ formatViennaDateTime(status.registration.recordedAt) }}</dd></div>
          <div><dt>Kassen-ID</dt><dd class="mono">{{ status.registerId }}</dd></div>
        </dl>
        <div v-if="!steps.find(step => step.id === 'verification')?.done" class="actions">
          <button type="button" class="primary-button to-verification" :disabled="busy" @click="choose('verification')">
            <ScanQrCode :size="18" aria-hidden="true" /> Weiter: Startbeleg prüfen
          </button>
        </div>
      </div>

      <form v-else-if="selected === 'registration'" class="step-form registration-form" @submit.prevent="fiscal.confirmRegistration">
        <p class="muted">
          Melden Sie in FinanzOnline unter „Registrierkassen“ zuerst die Signaturerstellungseinheit, dann die Kasse.
          Diese Kasse übermittelt nichts selbst.
        </p>
        <p v-if="deadline" class="warning registration-deadline">
          <TriangleAlert :size="17" aria-hidden="true" /> Frist: binnen einer Woche nach Inbetriebnahme, spätestens {{ formatViennaDateTime(deadline) }}.
        </p>
        <dl class="facts">
          <div><dt>Kassen-ID</dt><dd class="mono">{{ status.registerId }}</dd></div>
          <div><dt>Zertifikat-Seriennummer (hex)</dt><dd class="mono">{{ status.signer?.certificateSerial }}</dd></div>
          <div><dt>Prüfwert AES-Schlüssel</dt><dd class="mono">{{ status.aesChecksum }}</dd></div>
          <div v-if="canReveal" class="key-row">
            <dt>AES-Schlüssel</dt>
            <dd>
              <span v-if="fiscal.revealedKey.value" class="mono aes-key">{{ fiscal.revealedKey.value }}</span>
              <button v-if="!fiscal.revealedKey.value" type="button" class="chip reveal-key" :disabled="busy" @click="fiscal.revealAesKey">
                <Eye :size="16" aria-hidden="true" /> 60 s anzeigen
              </button>
              <button v-else type="button" class="chip hide-key" @click="fiscal.hideAesKey">
                <EyeOff :size="16" aria-hidden="true" /> Verbergen
              </button>
            </dd>
          </div>
        </dl>
        <div class="form-grid">
          <label class="field">Registriert am
            <input v-model="forms.registration.registeredOn" type="date" :max="today" :disabled="busy" :aria-invalid="!!registrationDateError">
            <span v-if="registrationDateError" class="field-error">{{ registrationDateError }}</span>
          </label>
          <label class="field">Referenz aus FinanzOnline (optional)
            <input v-model="forms.registration.reference" maxlength="60" :disabled="busy">
          </label>
        </div>
        <label class="confirm-check">
          <input v-model="forms.registration.confirmSigner" type="checkbox" class="confirm-signer" :disabled="busy">
          Signaturerstellungseinheit mit der Zertifikat-Seriennummer in FinanzOnline registriert.
        </label>
        <label class="confirm-check">
          <input v-model="forms.registration.confirmRegister" type="checkbox" class="confirm-register" :disabled="busy">
          Kasse mit Kassen-ID und AES-Schlüssel in FinanzOnline registriert.
        </label>
        <div class="actions">
          <button type="submit" class="primary-button confirm-registration" :disabled="busy || !registrationReady">
            {{ action === 'registration' ? 'Wird gespeichert …' : 'Registrierung dokumentieren' }}
          </button>
        </div>
      </form>

      <!-- 6 Startbeleg prüfen -->
      <form v-else class="step-form verification-form" @submit.prevent="fiscal.recordVerification('start')">
        <ol class="howto">
          <li>In FinanzOnline unter „Registrierkassen“ einen Authentifizierungscode für die BMF-Belegcheck-App anfordern.</li>
          <li>BMF-Belegcheck-App am Handy öffnen und mit dem Authentifizierungscode freischalten.</li>
          <li>QR-Code des gedruckten Startbelegs <strong>{{ status.startReceipt?.receiptNumber }}</strong> scannen.</li>
          <li>Angezeigtes Ergebnis hier eintragen. Diese Kasse prüft nicht selbst online.</li>
          <li>Prüfprotokoll (Ergebnis der App) zusammen mit dem Startbeleg aufbewahren (§ 6 Abs. 4, § 132 BAO).</li>
        </ol>
        <p v-if="status.startVerification?.result === 'failed'" class="banner banner--error inline previous-failed" role="alert">
          Letzte Prüfung am {{ formatIsoDate(status.startVerification.checkedOn) }} fehlgeschlagen: {{ status.startVerification.note }}.
          Verkäufe bleiben gesperrt. Ursache klären (z. B. Registrierungsdaten in FinanzOnline) und den Startbeleg erneut prüfen.
        </p>
        <div class="result-toggle" role="radiogroup" aria-label="Ergebnis der Belegcheck-App">
          <button type="button" role="radio" class="kind-button result-ok" :aria-checked="verification.result === 'ok'" :disabled="busy" @click="verification.result = 'ok'">
            <CircleCheck :size="22" aria-hidden="true" /><span><strong>Prüfung erfolgreich</strong><small>Signatur und Umsatzzähler gültig</small></span>
          </button>
          <button type="button" role="radio" class="kind-button result-failed" :aria-checked="verification.result === 'failed'" :disabled="busy" @click="verification.result = 'failed'">
            <TriangleAlert :size="22" aria-hidden="true" /><span><strong>Prüfung fehlgeschlagen</strong><small>App meldet einen Fehler</small></span>
          </button>
        </div>
        <div class="form-grid">
          <label class="field">Geprüft am
            <input v-model="verification.checkedOn" type="date" :max="today" :disabled="busy" :aria-invalid="!!verificationDateError">
            <span v-if="verificationDateError" class="field-error">{{ verificationDateError }}</span>
          </label>
          <label class="field">Geprüft von
            <input v-model="verification.checkedBy" class="checked-by" maxlength="60" autocomplete="name" :disabled="busy">
          </label>
          <label class="field wide">{{ verification.result === 'failed' ? 'Fehlermeldung der App (Pflicht)' : 'Anmerkung (optional)' }}
            <input v-model="verification.note" class="verification-note" maxlength="200" :disabled="busy">
          </label>
        </div>
        <div class="actions">
          <button type="submit" class="primary-button record-verification" :disabled="busy || !verificationReady">
            {{ action === 'verify-start' ? 'Wird gespeichert …' : 'Prüfergebnis protokollieren' }}
          </button>
        </div>
      </form>

      <p v-if="allDone" class="banner banner--info inline awaiting" role="status">
        Alle Schritte erledigt. Der Produktivbetrieb wird erst angezeigt, wenn das Kassensystem ihn bestätigt.
        <button type="button" class="chip" :disabled="busy" @click="fiscal.init">Status neu laden</button>
      </p>
    </section>
  </div>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped src="./fiscal.css"></style>
