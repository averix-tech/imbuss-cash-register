<script setup lang="ts">
import { CheckCircle2, ChevronLeft, ChevronRight, Download, ReceiptText, RefreshCw, TriangleAlert } from '@lucide/vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { formatEuro } from '../../domain/register'
import {
  formatIsoDate,
  formatSignedEuro,
  formatVatRate,
  formatViennaDateTime,
  isIsoDate,
  JOURNAL_LABELS,
  journalReference,
  MOVEMENT_LABELS,
  movementSignedCents,
  PAYMENT_LABELS,
  ref as reference,
  reportChecks,
  providerTotals,
  shiftDate,
  viennaDate,
} from './operations'
import { providerLabels } from '../payments/types'
import ReportTools from './ReportTools.vue'
import ShiftTable from './ShiftTable.vue'
import type { ReportReceipt } from './types'
import type { Operations } from './useOperations'

const props = defineProps<{ ops: Operations, canReadReceipts?: boolean, printReport?: (rows: import('../receipts/receipt').PrintRow[]) => Promise<boolean> }>()
const emit = defineEmits<{ copy: [receipt: ReportReceipt] }>()

const { report, reportDate, reportLoading, reportError, busy } = props.ops

const pendingRange = ref(false)
const dateText = ref(reportDate.value)
watch(reportDate, (value) => { dateText.value = value })

const today = ref(viennaDate())
let timer: ReturnType<typeof setInterval>
onMounted(() => {
  timer = setInterval(() => { today.value = viennaDate() }, 1000)
})
onUnmounted(() => clearInterval(timer))
const checks = computed(() => report.value ? reportChecks(report.value) : [])
const providers = computed(() => providerTotals(report.value))
const failedChecks = computed(() => checks.value.filter(check => !check.ok))
const empty = computed(() => !!report.value && report.value.detail !== false && report.value.journal.length === 0
  && report.value.receipts.length === 0 && report.value.movements.length === 0)
const openings = computed(() => report.value?.shifts.filter(shift =>
  report.value?.journal.some(entry => entry.kind === 'shift_open' && entry.shiftId === shift.shiftId),
) ?? [])
const locked = computed(() => busy.value || reportLoading.value)

function load(date: string): void {
  if (locked.value) return
  void props.ops.loadReport(date)
}

function onDateChange(): void {
  if (isIsoDate(dateText.value) && dateText.value <= viennaDate()) load(dateText.value)
  else dateText.value = reportDate.value
}

function step(days: number): void {
  const base = isIsoDate(dateText.value) ? dateText.value : reportDate.value
  const next = shiftDate(base, days)
  if (next > today.value) return
  load(next)
}
</script>

<template>
  <div class="panel report-panel">
    <div class="report-toolbar" role="group" aria-label="Berichtsdatum">
      <button type="button" class="ui-button ui-secondary secondary-button icon-text prev-day" :disabled="locked" aria-label="Vorheriger Tag" @click="step(-1)">
        <ChevronLeft :size="20" aria-hidden="true" />
      </button>
      <label class="field date-field">
        <span>Datum (Wien)</span>
        <input
          v-model="dateText"
          class="ui-field report-date"
          type="date"
          :max="today"
          :disabled="locked"
          @change="onDateChange"
        >
      </label>
      <button
        type="button"
        class="ui-button ui-secondary secondary-button icon-text next-day"
        :disabled="locked || reportDate >= today"
        aria-label="Nächster Tag"
        @click="step(1)"
      >
        <ChevronRight :size="20" aria-hidden="true" />
      </button>
      <button type="button" class="ui-button ui-secondary secondary-button today-button" :disabled="locked || reportDate === today" @click="load(today)">
        Heute
      </button>
      <button type="button" class="ui-button ui-secondary secondary-button icon-text reload-report" :disabled="locked" @click="ops.reloadReport()">
        <RefreshCw :size="18" aria-hidden="true" /> Aktualisieren
      </button>
      <button type="button" class="ui-button ui-primary primary-button icon-text export-csv" :disabled="locked || !report || pendingRange || failedChecks.length > 0" @click="ops.exportReport()">
        <Download :size="19" aria-hidden="true" /> CSV exportieren
      </button>
    </div>

    <ReportTools v-if="ops.periods" :today="today" :ops="ops" :blocked="!!failedChecks.length" :print-report="printReport"
      @pending-range="pendingRange = $event" />
    <p v-if="reportError" class="banner banner--error report-error" role="alert">{{ reportError }}</p>
    <p v-if="reportLoading" class="muted">Tagesbericht wird geladen …</p>

    <template v-if="report">
      <h3 class="report-title">
        {{ report.endDate && report.date !== report.endDate ? 'Kassenbericht' : 'Tagesbericht' }} {{ formatIsoDate(report.date) }}
        <template v-if="report.endDate && report.date !== report.endDate"> – {{ formatIsoDate(report.endDate) }}</template>
      </h3>
      <p v-if="report.detail === false">{{ report.checkedReceipts }} geprüfte Belege · Zusammenfassung ohne Einzelbuchungen</p>
      <p class="muted">Erstellt {{ formatViennaDateTime(report.generatedAt) }} · {{ report.fiscal ? 'RKSV · ab Inbetriebnahme' : 'DEMO – KEIN FISKALBELEG' }}</p>

      <p v-if="empty" class="empty-report" role="status">An diesem Tag gibt es keine Buchungen.</p>

      <div class="kpis">
        <div class="kpi kpi-sales">
          <span>Verkäufe ({{ report.sales.count }})</span>
          <strong>{{ formatEuro(report.sales.amountCents) }}</strong>
        </div>
        <div class="kpi kpi-reversals">
          <span>Stornos ({{ report.reversals.count }})</span>
          <strong>{{ formatEuro(report.reversals.amountCents) }}</strong>
        </div>
        <div class="kpi kpi-net">
          <span>Umsatz</span>
          <strong>{{ formatEuro(report.revenueCents) }}</strong>
        </div>
      </div>

      <p v-if="failedChecks.length === 0" class="check check--ok" role="status">
        <CheckCircle2 :size="17" aria-hidden="true" /> Summen stimmen mit dem Buchungsjournal überein.
      </p>
      <div v-else class="check check--fail" role="alert">
        <TriangleAlert :size="17" aria-hidden="true" />
        <div>
          <strong>Abweichung zwischen Bericht und Journal. CSV-Export gesperrt.</strong>
          <ul>
            <li v-for="check in failedChecks" :key="check.label">
              <template v-if="check.mismatch">{{ check.label }}</template>
              <template v-else>{{ check.label }}: erwartet {{ check.count ? check.expectedCents : formatEuro(check.expectedCents) }}, gefunden {{ check.count ? check.actualCents : formatEuro(check.actualCents) }}</template>
            </li>
          </ul>
        </div>
      </div>

      <div class="report-grid">
        <section class="card" aria-labelledby="report-payments">
          <h4 id="report-payments">Zahlungsarten</h4>
          <table class="data-table payments-table">
            <thead>
              <tr><th scope="col">Art</th><th scope="col" class="num">Verkäufe</th><th scope="col" class="num">Stornos</th><th scope="col" class="num">Saldo</th></tr>
            </thead>
            <tbody>
              <tr v-for="payment in report.payments" :key="payment.method" :data-method="payment.method">
                <th scope="row">{{ PAYMENT_LABELS[payment.method] }}</th>
                <td class="num">{{ formatEuro(payment.salesCents) }}</td>
                <td class="num neg">{{ formatEuro(payment.reversalCents) }}</td>
                <td class="num strong">{{ formatEuro(payment.totalCents) }}</td>
              </tr>
              <tr v-for="[provider, amounts] in providers" :key="provider" class="sub-row">
                <th scope="row">{{ providerLabels[provider] }}</th>
                <td class="num">{{ formatEuro(amounts.sales) }}</td>
                <td class="num neg">{{ formatEuro(amounts.reversals) }}</td>
                <td class="num">{{ formatEuro(amounts.sales + amounts.reversals) }}</td>
              </tr>
            </tbody>
          </table>
          <p v-if="report.cardRefundsConfirmedCents" class="check check--ok confirmed-refunds">
            Am Berichtstag bestätigte Kartenerstattungen · {{ formatEuro(report.cardRefundsConfirmedCents) }}
          </p>
          <p v-if="report.openCardRefundCents" class="warning">
            Kartenerstattungen für diesen Tag noch offen · {{ formatEuro(report.openCardRefundCents) }}
          </p>
        </section>

        <section class="card" aria-labelledby="report-vat">
          <h4 id="report-vat">Umsatzsteuer nach Stornos</h4>
          <p v-if="report.vat.length === 0" class="muted">Keine Umsätze.</p>
          <table v-else class="data-table vat-table">
            <thead>
              <tr><th scope="col">Satz</th><th scope="col" class="num">Netto</th><th scope="col" class="num">USt</th><th scope="col" class="num">Brutto</th></tr>
            </thead>
            <tbody>
              <template v-for="group in report.vat" :key="group.vatRate">
                <tr :data-rate="group.vatRate" class="vat-total-row">
                  <th scope="row">{{ formatVatRate(group.vatRate) }}</th>
                  <td class="num">{{ formatEuro(group.total.netCents) }}</td>
                  <td class="num">{{ formatEuro(group.total.vatCents) }}</td>
                  <td class="num strong">{{ formatEuro(group.total.grossCents) }}</td>
                </tr>
                <tr v-if="group.reversals.grossCents !== 0" class="sub-row">
                  <th scope="row">Stornos</th>
                  <td class="num neg">{{ formatEuro(group.reversals.netCents) }}</td>
                  <td class="num neg">{{ formatEuro(group.reversals.vatCents) }}</td>
                  <td class="num neg">{{ formatEuro(group.reversals.grossCents) }}</td>
                </tr>
              </template>
            </tbody>
          </table>
        </section>
      </div>

      <section v-if="!empty" class="card" aria-labelledby="report-cash">
        <h4 id="report-cash">Bargeld im Berichtszeitraum</h4>
        <dl class="cash-summary" :class="{ tipped: report.tipCents }">
          <div><dt>Bar nach Stornos</dt><dd>{{ formatEuro(report.payments.find(p => p.method === 'cash')?.totalCents ?? 0) }}</dd></div>
          <div v-if="report.tipCents"><dt>Bartrinkgeld</dt><dd>{{ formatSignedEuro(report.tipCents) }}</dd></div>
          <div><dt>Einlagen</dt><dd>{{ formatSignedEuro(report.depositsCents) }}</dd></div>
          <div><dt>Entnahmen</dt><dd>{{ formatEuro(-report.withdrawalsCents) }}</dd></div>
          <div><dt>Veränderung</dt><dd>{{ formatSignedEuro(report.cashFlowCents) }}</dd></div>
        </dl>
      </section>

      <section v-if="report.shifts.length" class="card" aria-labelledby="report-shifts">
        <h4 id="report-shifts">Im Berichtszeitraum eröffnete oder abgeschlossene Schichten</h4>
        <p class="muted">Soll und Ist beziehen sich jeweils auf die gesamte Schicht.</p>
        <ShiftTable :shifts="report.shifts" />
      </section>

      <section v-if="report.detail !== false" class="card" aria-labelledby="report-receipts">
        <h4 id="report-receipts">Belege</h4>
        <p v-if="report.receipts.length === 0" class="muted">Keine Belege.</p>
        <div v-else class="table-wrap">
          <table class="data-table receipts-table">
            <thead>
              <tr>
                <th scope="col">Beleg</th><th scope="col">Zeit</th><th scope="col">Art</th>
                <th scope="col" class="num">Betrag</th><th scope="col" class="num">Bar</th><th scope="col" class="num">Karte</th>
                <th v-if="canReadReceipts" scope="col" class="num">Nachdruck</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="receipt in report.receipts" :key="receipt.saleId" :class="{ 'row-reversal': receipt.isReversal }">
                <th scope="row">{{ receipt.isReversal ? reference.reversal(receipt.saleId) : reference.sale(receipt.saleId) }}</th>
                <td>{{ formatViennaDateTime(receipt.createdAt) }}</td>
                <td>
                  {{ receipt.isReversal ? 'Storno' : 'Verkauf' }}
                  <template v-if="receipt.reversalOfSaleId !== null"> zu {{ reference.sale(receipt.reversalOfSaleId) }}</template>
                </td>
                <td class="num strong">{{ formatEuro(receipt.totalCents) }}</td>
                <td class="num">{{ formatEuro(receipt.cashCents) }}
                  <small v-if="receipt.tipCents"><br>Trinkgeld {{ formatSignedEuro(receipt.tipCents) }}</small>
                </td>
                <td class="num">{{ formatEuro(receipt.cardCents) }}
                  <small v-if="receipt.terminal"><br>{{ providerLabels[receipt.terminal.provider] }}</small>
                </td>
                <td v-if="canReadReceipts" class="num">
                  <button type="button" class="ui-button ui-secondary report-copy" :disabled="locked || failedChecks.length > 0"
                    :aria-label="(receipt.isReversal ? 'Stornobeleg ' : 'Beleg ') + receipt.saleId + ' als Kopie öffnen'"
                    @click="emit('copy', receipt)">
                    <ReceiptText :size="17" aria-hidden="true" /> Kopie
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>

      <section class="card" aria-labelledby="report-movements">
        <h4 v-if="report.drawer">Kassenlade</h4>
        <p v-if="report.drawer">Öffnungen {{ report.drawer.total }} · mit Beleg {{ report.drawer.withSale }} · ohne Beleg {{ report.drawer.manual }}</p>
        <h4 v-if="report.detail !== false" id="report-movements">Kassenbewegungen</h4>
        <p v-if="report.detail === false">Einzelbewegungen im Tagesbericht abrufen.</p>
        <p v-else-if="!openings.length && !report.movements.length" class="muted">Keine Einlagen oder Entnahmen.</p>
        <table v-else class="data-table movements-table">
          <thead>
            <tr><th scope="col">Ref.</th><th scope="col">Zeit</th><th scope="col">Art</th><th scope="col">Grund</th><th scope="col" class="num">Betrag</th></tr>
          </thead>
          <tbody>
            <tr v-for="shift in openings" :key="reference.shift(shift.shiftId)">
              <th scope="row">{{ reference.shift(shift.shiftId) }}</th>
              <td>{{ formatViennaDateTime(shift.openedAt) }}</td>
              <td colspan="2">Anfangsbestand</td>
              <td class="num">{{ formatEuro(shift.openingCents) }}</td>
            </tr>
            <tr v-for="movement in report.movements" :key="movement.movementId">
              <th scope="row">{{ reference.movement(movement.movementId) }}</th>
              <td>{{ formatViennaDateTime(movement.createdAt) }}</td>
              <td>{{ MOVEMENT_LABELS[movement.kind] }}</td>
              <td class="wrap"><bdi>{{ movement.reason }}</bdi></td>
              <td class="num" :class="movement.kind === 'withdrawal' ? 'neg' : 'pos'">{{ formatSignedEuro(movementSignedCents(movement)) }}</td>
            </tr>
          </tbody>
        </table>
      </section>

      <section v-if="report.detail !== false" class="card" aria-labelledby="report-journal">
        <h4 id="report-journal">Buchungsjournal ({{ report.journal.length }} Zeilen)</h4>
        <p v-if="report.journal.length === 0" class="muted">Keine Journalzeilen.</p>
        <div v-else class="table-wrap">
          <table class="data-table journal-table">
            <thead>
              <tr>
                <th scope="col">Nr.</th><th scope="col">Zeit</th><th scope="col">Vorgang</th><th scope="col">Referenz</th>
                <th scope="col">Schicht</th><th scope="col" class="num">Betrag</th><th scope="col" class="num">Bargeld</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="entry in report.journal" :key="entry.entryId" :data-kind="entry.kind">
                <th scope="row">{{ reference.journal(entry.entryId) }}</th>
                <td>{{ formatViennaDateTime(entry.createdAt) }}</td>
                <td>{{ JOURNAL_LABELS[entry.kind] }}</td>
                <td>{{ journalReference(entry) }}</td>
                <td>{{ entry.shiftId === null ? '–' : reference.shift(entry.shiftId) }}</td>
                <td class="num">{{ formatEuro(entry.amountCents) }}</td>
                <td class="num">{{ formatEuro(entry.cashCents) }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </template>
  </div>
</template>

<style scoped src="./operations.css"></style>

<style scoped>
.receipts-table tbody :is(td, th) { vertical-align: middle; }
.receipts-table .report-copy { min-height: 44px; padding-inline: 12px; }
.report-toolbar :is(.prev-day, .next-day) { width: 52px; padding-inline: 0; }
</style>
