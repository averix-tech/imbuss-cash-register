<script setup lang="ts">
import { ClipboardList, Landmark, RefreshCw, ShieldAlert } from '@lucide/vue'
import { computed, onUnmounted, ref } from 'vue'
import {
  formatDuration,
  formatViennaDateTime,
  hoursSince,
  OUTAGE_REPORT_HOURS,
  outageReportFrom,
} from './fiscal'
import type { FiscalOutage } from './types'
import type { Fiscal } from './useFiscal'

const props = defineProps<{ fiscal: Fiscal, outage: FiscalOutage }>()
const { busy, action } = props.fiscal

// Dauer jede Minute neu berechnen, damit die 48-Stunden-Grenze sichtbar wird.
const now = ref(new Date())
const timer = setInterval(() => { now.value = new Date() }, 60_000)
onUnmounted(() => clearInterval(timer))

const hours = computed(() => hoursSince(props.outage.since, now.value))
const mustReport = computed(() => now.value.getTime() - Date.parse(props.outage.since) > OUTAGE_REPORT_HOURS * 3_600_000)
const reportFrom = computed(() => outageReportFrom(props.outage.since))
</script>

<template>
  <section class="card outage-card" role="alert" aria-labelledby="outage-title">
    <h3 id="outage-title"><ShieldAlert :size="22" aria-hidden="true" /> Sicherheitseinrichtung ausgefallen</h3>
    <dl class="facts outage-facts">
      <div><dt>Seit</dt><dd>{{ formatViennaDateTime(outage.since) }}</dd></div>
      <div><dt>Dauer</dt><dd class="outage-duration">{{ formatDuration(hours) }}</dd></div>
      <div><dt>Belege ohne Signatur</dt><dd class="outage-count">{{ outage.unsignedReceipts }}</dd></div>
      <div><dt>Ursache</dt><dd>{{ outage.reason }}{{ outage.detected ? ' (von der Kasse erkannt)' : '' }}</dd></div>
    </dl>
    <ol class="howto">
      <li>
        Auf eine funktionierende Ersatzkasse wechseln. Nur wenn das nicht möglich ist, hier weiter kassieren. Jeder Beleg trägt „Sicherheitseinrichtung ausgefallen“ und wird im DEP gespeichert (§ 17 Abs. 4).
      </li>
      <li :class="{ urgent: mustReport }" class="report-step">
        <template v-if="mustReport">
          <strong>Ausfall jetzt in FinanzOnline melden:</strong> Er dauert länger als {{ OUTAGE_REPORT_HOURS }} Stunden.
          Beginn, Ursache und betroffenes Gerät angeben (§ 17 Abs. 1–2).
        </template>
        <template v-else>
          Dauert der Ausfall über {{ OUTAGE_REPORT_HOURS }} Stunden (ab {{ reportFrom ? formatViennaDateTime(reportFrom) : '–' }}),
          ist er ohne unnötigen Aufschub in FinanzOnline zu melden (§ 17 Abs. 1).
        </template>
      </li>
      <li>
        Nach der Behebung: Signaturgerät wiederherstellen. Die Kasse erstellt dann einen signierten Sammelbeleg über
        0,00 €. Ein gemeldeter Ausfall ist danach in FinanzOnline zu beenden (§ 17 Abs. 6).
      </li>
    </ol>
    <div class="actions">
      <button type="button" class="primary-button recover" :disabled="busy" @click="fiscal.recoverSigner">
        <RefreshCw :size="18" aria-hidden="true" /> {{ action === 'recover' ? 'Wird geprüft …' : 'Wiederherstellen & Sammelbeleg erstellen' }}
      </button>
    </div>
  </section>

  <section class="card fallback-card" aria-labelledby="fallback-title">
    <h3 id="fallback-title"><ClipboardList :size="20" aria-hidden="true" /> Wenn die ganze Kasse ausfällt</h3>
    <p class="muted">
      Wenn keine Ersatzkasse verfügbar ist, Belege händisch mit Durchschrift ausstellen und die Zweitschriften aufbewahren. Nach der Wiederinbetriebnahme
      die Umsätze in der Kasse nacherfassen (§ 17 Abs. 5).
    </p>
  </section>

  <section class="card permanent-card" aria-labelledby="permanent-title">
    <h3 id="permanent-title"><Landmark :size="20" aria-hidden="true" /> Signaturkarte endgültig defekt?</h3>
    <p class="muted">
      Diese Kasse unterstützt keinen Wechsel der Signaturkarte: Signaturgerät und Zertifikat sind seit dem Startbeleg
      festgeschrieben, ein anderes Zertifikat wird abgelehnt. „Wiederherstellen“ funktioniert nur mit derselben Karte.
    </p>
    <ol class="howto permanent-steps">
      <li>Weiter mit Ersatzkasse oder, falls nicht möglich, mit Belegen „Sicherheitseinrichtung ausgefallen“ arbeiten.</li>
      <li>Den Ausfall in FinanzOnline melden (§ 17 Abs. 1–2) und das DEP exportieren und sichern.</li>
      <li>Vor dem Einsatz einer neuen Karte fachlich klären lassen (Kassenhersteller, Steuerberatung oder Finanzamt), wie Außer- und Neuinbetriebnahme mit neuer Signaturerstellungseinheit erfolgen (§ 17 Abs. 7). Keine eigenen Umbauten an der Kasse.</li>
    </ol>
  </section>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped src="./fiscal.css"></style>
