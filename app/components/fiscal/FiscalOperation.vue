<script setup lang="ts">
import {
  CalendarCheck,
  CalendarDays,
  CircleCheck,
  Download,
  GraduationCap,
  KeyRound,
  ReceiptText,
  ScanQrCode,
  ShieldAlert,
  ShieldCheck,
  TriangleAlert,
} from '@lucide/vue'
import { computed, ref } from 'vue'
import { viennaDate } from '../operations/operations'
import CardPinForm from './CardPinForm.vue'
import {
  checkDateError,
  depBackupOverdue,
  formatMonth,
  formatIsoDate,
  formatViennaDateTime,
  needsCardPin,
  RECEIPT_LABELS,
  SPECIAL_RECEIPTS,
} from './fiscal'
import type { FiscalStatus, SpecialReceiptKind } from './types'
import type { Fiscal } from './useFiscal'

const props = defineProps<{ fiscal: Fiscal, status: FiscalStatus }>()
const { forms, busy, action, depResult } = props.fiscal

const ICONS: Record<SpecialReceiptKind, typeof ReceiptText> = {
  zero: ReceiptText,
  training: GraduationCap,
  monthly: CalendarDays,
  annual: CalendarCheck,
}

function dueText(kind: SpecialReceiptKind): string | null {
  if (kind === 'monthly' && props.status.due.monthly) return `Fällig für ${formatMonth(props.status.due.monthly)}`
  if (kind === 'annual' && props.status.due.annual) return `Fällig für ${props.status.due.annual}`
  return null
}

/**
 * PIN erneut eingeben, ohne die registrierte Karte zu ändern: nötig, wenn die
 * PIN nur für die Sitzung gespeichert werden kann oder (noch) keine vorliegt.
 */
const pinEntry = computed(() => props.status.mode === 'production'
  && needsCardPin(props.status.signer?.optionId)
  && (!props.status.cardPin?.configured || !!props.status.cardPin?.sessionOnly))

const backupOverdue = computed(() => depBackupOverdue(props.status.lastDepExportAt))

const today = viennaDate()
const annual = forms.annual
const annualDateError = computed(() => {
  const receipt = props.status.annualVerificationPending
  return checkDateError(annual.checkedOn, receipt ? viennaDate(new Date(receipt.createdAt)) : null, today)
})
const annualReady = computed(() =>
  !annualDateError.value && !!annual.result && !!annual.checkedBy.trim() && (annual.result === 'ok' || !!annual.note.trim()),
)

/** Nur der Trainingsbeleg ist während eines Signaturausfalls möglich; die übrigen Sonderbelege brauchen eine Signatur. */
const NEEDS_SIGNATURE: readonly SpecialReceiptKind[] = ['zero', 'monthly', 'annual']
function unavailable(kind: SpecialReceiptKind): boolean {
  return !!props.status.outage && NEEDS_SIGNATURE.includes(kind)
}

const closeId = ref('')
const replaceable = computed(() => props.status.annualVerification?.result === 'failed'
  && props.status.annualVerification.receiptNumber === props.status.annualVerificationPending?.receiptNumber)
const confirmOutage = ref(false)
async function beginOutage(): Promise<void> {
  if (!confirmOutage.value) return
  if (await props.fiscal.beginOutage()) confirmOutage.value = false
}
</script>

<template>
  <div class="operation">
    <section class="card overview" aria-labelledby="fiscal-overview-title">
      <h3 id="fiscal-overview-title"><ShieldCheck :size="20" aria-hidden="true" /> Signatur &amp; Kasse</h3>
      <dl class="facts">
        <div><dt>Kassen-ID</dt><dd class="mono">{{ status.registerId }}</dd></div>
        <div><dt>Zertifikat</dt><dd class="mono">{{ status.signer?.certificateSerial ?? '–' }}</dd></div>
        <div v-if="status.signer?.validUntil"><dt>Gültig bis</dt><dd>{{ formatViennaDateTime(status.signer.validUntil) }}</dd></div>
        <div>
          <dt>Letzter Beleg</dt>
          <dd class="last-receipt">
            {{ status.lastReceipt ? `${RECEIPT_LABELS[status.lastReceipt.kind]} ${status.lastReceipt.receiptNumber} · ${formatViennaDateTime(status.lastReceipt.createdAt)}` : '–' }}
          </dd>
        </div>
      </dl>
    </section>

    <section v-if="pinEntry" class="card card-pin-card" aria-labelledby="card-pin-title">
      <h3 id="card-pin-title"><KeyRound :size="20" aria-hidden="true" /> Karten-PIN</h3>
      <p class="muted">Die registrierte Signaturkarte bleibt unverändert. Nur die PIN wird geprüft und für die Signatur übernommen.</p>
      <CardPinForm :fiscal="fiscal" :card-pin="status.cardPin" />
    </section>

    <details v-if="status.annualVerifications?.length" class="card annual-history">
      <summary>Prüfprotokolle der Jahresbelege ({{ status.annualVerifications.length }})</summary>
      <p v-for="(record, i) in status.annualVerifications" :key="i">
        <strong>Nr. {{ record.receiptNumber }} · {{ record.result === 'ok' ? 'Erfolgreich' : 'Fehlgeschlagen' }}</strong>
        · {{ formatIsoDate(record.checkedOn) }} · {{ record.checkedBy }} · erfasst {{ formatViennaDateTime(record.recordedAt) }}
        <bdi v-if="record.note"> · {{ record.note }}</bdi>
      </p>
    </details>
    <section v-if="status.annualVerificationPending" class="card annual-card" aria-labelledby="annual-title">
      <h3 id="annual-title"><ScanQrCode :size="20" aria-hidden="true" /> Jahresbeleg {{ status.annualVerificationPending.receiptNumber }} prüfen</h3>
      <p class="muted">Ausgedruckten Jahresbeleg mit der BMF-Belegcheck-App scannen und das Ergebnis protokollieren (§ 8 Abs. 3).</p>
      <div v-if="replaceable" class="card">
        <strong>Negative Prüfung · {{ status.annualVerification?.note }}</strong>
        <p>Ursache klären und Signatur wiederherstellen. Bleibt das Original ungültig, einen neuen signierten Nullbeleg als Ersatz erstellen und prüfen. Original und Prüfprotokolle bleiben erhalten.</p>
        <button type="button" class="secondary-button replace-annual" :disabled="busy || !!status.outage" @click="fiscal.replaceAnnual">Ersatz für Jahresbeleg Nr. {{ status.annualVerificationPending.receiptNumber }} erstellen</button>
      </div>
      <form class="step-form" @submit.prevent="fiscal.recordVerification('annual')">
        <div class="result-toggle" role="radiogroup" aria-label="Ergebnis Jahresbeleg">
          <button type="button" role="radio" class="kind-button annual-ok" :aria-checked="annual.result === 'ok'" :disabled="busy" @click="annual.result = 'ok'">
            <CircleCheck :size="20" aria-hidden="true" /><span><strong>Erfolgreich</strong></span>
          </button>
          <button type="button" role="radio" class="kind-button annual-failed" :aria-checked="annual.result === 'failed'" :disabled="busy" @click="annual.result = 'failed'">
            <TriangleAlert :size="20" aria-hidden="true" /><span><strong>Fehlgeschlagen</strong></span>
          </button>
        </div>
        <div class="form-grid">
          <label class="field">Geprüft am
            <input v-model="annual.checkedOn" type="date" :max="today" :disabled="busy" :aria-invalid="!!annualDateError">
            <span v-if="annualDateError" class="field-error">{{ annualDateError }}</span>
          </label>
          <label class="field">Geprüft von<input v-model="annual.checkedBy" class="annual-by" maxlength="60" :disabled="busy"></label>
          <label class="field wide">{{ annual.result === 'failed' ? 'Fehlermeldung der App (Pflicht)' : 'Anmerkung (optional)' }}
            <input v-model="annual.note" maxlength="200" :disabled="busy">
          </label>
        </div>
        <div class="actions">
          <button type="submit" class="primary-button record-annual" :disabled="busy || !annualReady">
            {{ action === 'verify-annual' ? 'Wird gespeichert …' : 'Prüfergebnis protokollieren' }}
          </button>
        </div>
      </form>
    </section>

    <section v-if="status.mode === 'production'" class="card" aria-labelledby="special-title">
      <h3 id="special-title"><ReceiptText :size="20" aria-hidden="true" /> Sonderbelege</h3>
      <p class="muted">Monatsabschluss erst nach dem letzten Umsatz erstellen. Im Dezember dafür den Jahresbeleg wählen.</p>
      <p v-if="status.outage" id="special-outage-hint" class="warning special-outage" role="note">
        <TriangleAlert :size="17" aria-hidden="true" />
        Null-, Monats- und Jahresbeleg müssen signiert sein und sind während des Signaturausfalls gesperrt.
        Zuerst oben „Wiederherstellen &amp; Sammelbeleg erstellen“ ausführen, dann die fälligen Belege nachholen.
      </p>
      <div class="special-grid">
        <button
          v-for="entry in SPECIAL_RECEIPTS"
          :key="entry.kind"
          type="button"
          class="special-button"
          :class="[`special-${entry.kind}`, { 'special-button--due': dueText(entry.kind) }]"
          :disabled="busy || unavailable(entry.kind)"
          :aria-describedby="unavailable(entry.kind) ? 'special-outage-hint' : undefined"
          @click="fiscal.createSpecialReceipt(entry.kind)"
        >
          <component :is="ICONS[entry.kind]" :size="22" aria-hidden="true" />
          <strong>{{ action === `special-${entry.kind}` ? 'Wird erstellt …' : entry.title }}</strong>
          <small>{{ entry.hint }}</small>
          <em v-if="unavailable(entry.kind)" class="due blocked-hint">Erst nach Wiederherstellung</em>
          <em v-else-if="dueText(entry.kind)" class="due">{{ dueText(entry.kind) }}</em>
        </button>
      </div>
    </section>

    <section class="card dep-card" aria-labelledby="dep-title">
      <h3 id="dep-title"><Download :size="20" aria-hidden="true" /> Datenerfassungsprotokoll (DEP)</h3>
      <p class="muted">
        Alle Belege inklusive Training und Storno. Mindestens vierteljährlich auf einem externen Medium sichern (§ 7 Abs. 3).
        Letzter Export: <strong class="last-export">{{ status.lastDepExportAt ? formatViennaDateTime(status.lastDepExportAt) : 'noch nie' }}</strong>
      </p>
      <p v-if="backupOverdue" class="warning dep-overdue"><TriangleAlert :size="17" aria-hidden="true" /> Externe Sicherung fällig.</p>
      <div v-if="depResult" class="check dep-result" :class="depResult.structureValid && depResult.chainValid ? 'check--ok' : 'check--fail'">
        <CircleCheck v-if="depResult.structureValid && depResult.chainValid" :size="18" aria-hidden="true" />
        <TriangleAlert v-else :size="18" aria-hidden="true" />
        <div>
          <strong>{{ depResult.receiptCount }} Belege · <bdi>{{ depResult.path }}</bdi></strong>
          <p>Struktur {{ depResult.structureValid ? 'gültig' : 'ungültig' }} · Signaturkette {{ depResult.chainValid ? 'lückenlos' : 'fehlerhaft' }}</p>
          <ul v-if="depResult.issues.length"><li v-for="issue in depResult.issues" :key="issue">{{ issue }}</li></ul>
        </div>
      </div>
      <div class="actions">
        <button type="button" class="primary-button export-dep" :disabled="busy" @click="fiscal.exportDep">
          <Download :size="18" aria-hidden="true" /> {{ action === 'dep' ? 'Wird exportiert …' : 'DEP exportieren & prüfen' }}
        </button>
      </div>
    </section>

    <section v-if="status.mode === 'production' && !status.outage" class="card outage-entry" aria-labelledby="outage-entry-title">
      <h3 id="outage-entry-title"><ShieldAlert :size="20" aria-hidden="true" /> Signaturausfall erfassen</h3>
      <p class="muted">Nur wenn das Signaturgerät nicht mehr signiert, z. B. Karte defekt oder Kartenleser fehlt.</p>
      <form class="field-row" @submit.prevent="beginOutage">
        <label class="field grow">Ursache
          <input v-model="forms.outageReason" class="outage-reason" maxlength="120" placeholder="z. B. Signaturkarte nicht lesbar" :disabled="busy">
        </label>
        <label class="confirm-check">
          <input v-model="confirmOutage" type="checkbox" class="confirm-outage" :disabled="busy || !forms.outageReason.trim()">
          Belege ab jetzt ohne Signatur
        </label>
        <button type="submit" class="danger-button begin-outage" :disabled="busy || !confirmOutage || !forms.outageReason.trim()">
          {{ action === 'outage' ? 'Wird erfasst …' : 'Ausfall erfassen' }}
        </button>
      </form>
    </section>
    <details v-if="status.mode === 'production' && !status.outage" class="card decommission">
      <summary>Kasse endgültig außer Betrieb nehmen</summary>
      <p>Schicht abschließen und fällige Belege prüfen. Der signierte Schlussbeleg über 0,00 € beendet die Belegkette endgültig. Danach sind keine Verkäufe oder Stornos mehr möglich.</p>
      <label class="field">Zum Bestätigen Kassen-ID „{{ status.registerId }}“ eingeben
        <input v-model="closeId" autocomplete="off" class="confirm-close-id" :disabled="busy">
      </label>
      <button type="button" class="danger-button close-register" :disabled="busy || !closeId || closeId !== status.registerId || !!status.annualVerificationPending" @click="fiscal.closeRegister(closeId)">Schlussbeleg erstellen &amp; Kasse stilllegen</button>
    </details>
  </div>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped src="./fiscal.css"></style>
