<script setup lang="ts">
import {
  CalendarCheck,
  CalendarDays,
  CircleCheck,
  Download,
  GraduationCap,
  ReceiptText,
  ScanQrCode,
  ShieldAlert,
  ShieldCheck,
  TriangleAlert,
} from '@lucide/vue'
import { computed, ref } from 'vue'
import { viennaDate } from '../operations/operations'
import {
  checkDateError,
  depBackupOverdue,
  formatMonth,
  formatViennaDateTime,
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

    <section v-if="status.annualVerificationPending" class="card annual-card" aria-labelledby="annual-title">
      <h3 id="annual-title"><ScanQrCode :size="20" aria-hidden="true" /> Jahresbeleg {{ status.annualVerificationPending.receiptNumber }} prüfen</h3>
      <p class="muted">Ausgedruckten Jahresbeleg mit der BMF-Belegcheck-App scannen und das Ergebnis protokollieren (§ 8 Abs. 3).</p>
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

    <section class="card" aria-labelledby="special-title">
      <h3 id="special-title"><ReceiptText :size="20" aria-hidden="true" /> Sonderbelege</h3>
      <p class="muted">Monatsabschluss erst nach dem letzten Umsatz erstellen. Im Dezember dafür den Jahresbeleg wählen.</p>
      <div class="special-grid">
        <button
          v-for="entry in SPECIAL_RECEIPTS"
          :key="entry.kind"
          type="button"
          class="special-button"
          :class="[`special-${entry.kind}`, { 'special-button--due': dueText(entry.kind) }]"
          :disabled="busy"
          @click="fiscal.createSpecialReceipt(entry.kind)"
        >
          <component :is="ICONS[entry.kind]" :size="22" aria-hidden="true" />
          <strong>{{ action === `special-${entry.kind}` ? 'Wird erstellt …' : entry.title }}</strong>
          <small>{{ entry.hint }}</small>
          <em v-if="dueText(entry.kind)" class="due">{{ dueText(entry.kind) }}</em>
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

    <section v-if="!status.outage" class="card outage-entry" aria-labelledby="outage-entry-title">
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
  </div>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped src="./fiscal.css"></style>
