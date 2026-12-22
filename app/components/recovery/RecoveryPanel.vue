<script setup lang="ts">
import { ArchiveRestore, CircleAlert, FileCheck2, HardDriveDownload, Info, ShieldCheck, TriangleAlert } from '@lucide/vue'
import { computed, nextTick, onUnmounted, ref, watch } from 'vue'
import { formatEuro } from '../../domain/register'
import { formatViennaDateTime } from '../operations/operations'
import { cleanPath, describeProblem, isBackupSummary, MIN_BACKUP_PASSWORD_LENGTH, passwordProblem, sameBackup } from './recovery'
import type { BackupSummary, OpenDraft, RecoveryAction, RecoveryProblem, RecoveryStorage } from './types'

/**
 * Schicht → Datensicherung: externe, passwortgeschützte Sicherung erstellen,
 * vorhandene Sicherung prüfen und erst danach ausdrücklich bestätigt
 * wiederherstellen. Passwörter liegen nur in den Eingabefeldern und werden
 * nach Abschluss geleert; sie werden weder gespeichert noch protokolliert.
 */
const props = defineProps<{
  storage: RecoveryStorage
  /** Offene oder geparkte Bestellung vorhanden: Wiederherstellung gesperrt. */
  draftOpen?: boolean
  /** Bestellung, die eine externe Sicherung nicht enthalten würde. */
  openDraft?: OpenDraft | null
}>()
const emit = defineEmits<{
  /** true, solange ein Vorgang läuft (zum Sperren des umgebenden Dialogs). */
  busy: [busy: boolean]
  /** Wiederherstellung abgeschlossen; Verkauf erst nach Kontinuitätsprüfung freigeben. */
  restored: [summary: BackupSummary]
}>()

const busy = ref<RecoveryAction | null>(null)
watch(() => busy.value !== null, value => emit('busy', value))

// Sicherung erstellen
const destination = ref('')
const exportPassword = ref('')
const exportConfirm = ref('')
const exportTouched = ref(false)
const exported = ref<{ summary: BackupSummary, path: string }>()
const exportError = ref<RecoveryProblem>()

// Prüfen und Wiederherstellen
const source = ref('')
const sourcePassword = ref('')
/** Geprüfte Sicherung, gebunden an genau die Eingaben der Prüfung. */
const inspected = ref<{ summary: BackupSummary, version: number }>()
const inspectError = ref<RecoveryProblem>()
const restored = ref<BackupSummary>()
const acknowledged = ref(false)
const confirming = ref(false)
/** Jede Änderung von Datei oder Passwort macht Prüfung und Bestätigung ungültig. */
let inputVersion = 0
watch([source, sourcePassword], () => {
  inputVersion++
  inspected.value = undefined
  acknowledged.value = false
  confirming.value = false
})

// Ein Erfolg gilt nur für das tatsächlich beschriebene Ziel.
watch(destination, () => { exported.value = undefined })
/** Ausdrückliche Bestätigung, ohne die offene Bestellung zu sichern; gilt nur für genau diesen Entwurf. */
const draftAccepted = ref(false)
watch(() => JSON.stringify(props.openDraft ?? null), () => { draftAccepted.value = false })
const draftBlocksExport = computed(() => !!props.openDraft && !draftAccepted.value)

const destinationPath = computed(() => cleanPath(destination.value))
const exportPasswordError = computed(() => passwordProblem(exportPassword.value, exportConfirm.value))
const canExport = computed(() => !busy.value && !!destinationPath.value && !exportPasswordError.value && !draftBlocksExport.value)
const sourcePath = computed(() => cleanPath(source.value))
const canInspect = computed(() => !busy.value && !!sourcePath.value && sourcePassword.value.length > 0)
const verified = computed(() => inspected.value?.version === inputVersion ? inspected.value.summary : undefined)
const canRestore = computed(() => !busy.value && !props.draftOpen && !!verified.value && acknowledged.value)

function clearExportPasswords(): void {
  exportPassword.value = ''
  exportConfirm.value = ''
  exportTouched.value = false
}

/** Entfernt das eingegebene Passwort aus Fehlertexten, falls das Backend es spiegelt. */
function problem(reason: unknown, action: RecoveryAction, password: string): RecoveryProblem {
  const found = describeProblem(reason, action)
  return password ? { ...found, message: found.message.split(password).join('•••') } : found
}

async function createBackup(): Promise<void> {
  exportTouched.value = true
  const path = destinationPath.value
  if (busy.value || !path || exportPasswordError.value || draftBlocksExport.value) return
  const password = exportPassword.value
  busy.value = 'export'
  exported.value = undefined
  exportError.value = undefined
  try {
    const summary = await props.storage.exportProtected(path, password)
    if (!isBackupSummary(summary)) throw new Error('Die Kasse hat keine vollständige Rückmeldung zur Sicherung geliefert. Datei nicht verwenden.')
    if (destinationPath.value === path) exported.value = { summary, path }
  } catch (reason) {
    exportError.value = problem(reason, 'export', password)
  } finally {
    clearExportPasswords()
    draftAccepted.value = false
    busy.value = null
  }
}

/** Nach behebbarer Ursache dieselbe Datei erneut prüfen: Pfad bleibt, Passwort wird neu eingegeben. */
function retrySameFile(): void {
  if (busy.value) return
  sourcePasswordInput.value?.focus()
}

/** Übernimmt die eben erstellte Datei in die Prüfung. Das Passwort muss erneut eingegeben werden. */
function inspectExported(): void {
  if (busy.value || !exported.value) return
  source.value = exported.value.path
  sourcePassword.value = ''
  void nextTick(() => sourcePasswordInput.value?.focus())
}

async function inspect(): Promise<void> {
  const path = sourcePath.value
  if (!canInspect.value || !path) return
  const password = sourcePassword.value
  const version = inputVersion
  busy.value = 'inspect'
  inspectError.value = undefined
  restored.value = undefined
  try {
    const summary = await props.storage.inspectProtected(path, password)
    if (!isBackupSummary(summary)) throw new Error('Die Prüfung lieferte keine vollständigen Angaben. Sicherung nicht verwenden.')
    // Eingaben während der Prüfung geändert: Ergebnis gehört nicht mehr zur Anzeige.
    if (version === inputVersion) inspected.value = { summary, version }
  } catch (reason) {
    inspectError.value = problem(reason, 'inspect', password)
    if (version === inputVersion) sourcePassword.value = ''
  } finally {
    busy.value = null
  }
}

function askRestore(): void {
  if (!canRestore.value) return
  confirming.value = true
}

async function restore(): Promise<void> {
  const expected = verified.value
  const path = sourcePath.value
  if (!confirming.value || !canRestore.value || !expected || !path) return
  const password = sourcePassword.value
  busy.value = 'restore'
  inspectError.value = undefined
  try {
    const summary = await props.storage.restoreProtected(path, password, expected)
    if (!isBackupSummary(summary) || !sameBackup(summary, expected)) {
      throw new Error('Der wiederhergestellte Stand weicht von der geprüften Sicherung ab. Kasse nicht verwenden, neu starten und Kassenstand prüfen.')
    }
    restored.value = summary
    emit('restored', summary)
  } catch (reason) {
    inspectError.value = problem(reason, 'restore', password)
  } finally {
    // Nach Abschluss ist eine neue Prüfung mit erneuter Passworteingabe nötig.
    source.value = restored.value ? '' : source.value
    sourcePassword.value = ''
    busy.value = null
  }
}

// Auf kleinen Touchscreens sind die Rückmeldungen unterhalb der Eingaben.
const panel = ref<HTMLElement>()
watch([verified, exportError, inspectError, exported, confirming], () => {
  const selector = confirming.value ? '.restore-confirm' : verified.value ? '.inspect-done'
    : inspectError.value ? '.inspect-error' : exportError.value ? '.export-error' : exported.value ? '.export-done' : '.recovery-head'
  panel.value?.querySelector(selector)?.scrollIntoView?.({ block: verified.value && !confirming.value ? 'start' : 'nearest' })
}, { flush: 'post' })

const sourcePasswordInput = ref<HTMLInputElement>()
onUnmounted(() => {
  clearExportPasswords()
  sourcePassword.value = ''
})

function count(n: number, one: string, many: string): string {
  return `${n} ${n === 1 ? one : many}`
}
</script>

<template>
  <div ref="panel" class="panel recovery-panel" :aria-busy="!!busy">
    <header v-show="!verified" class="recovery-head">
      <div>
        <p class="eyebrow">Schicht</p>
        <h3 class="recovery-title">Datensicherung</h3>
      </div>
    </header>

    <section v-show="!verified" class="card recovery-info" aria-labelledby="recovery-info-title">
      <h3 id="recovery-info-title"><Info :size="20" aria-hidden="true" /> Zwei Arten von Sicherung</h3>
      <ul class="info-list">
        <li><strong>Automatische Kopie:</strong> entsteht laufend auf diesem Gerät. Sie hilft nach Abstürzen, geht aber mit dem Gerät verloren.</li>
        <li><strong>Externe geschützte Sicherung:</strong> wird hier mit Passwort auf USB-Stick oder Laufwerk geschrieben. Sie ist für Defekt, Diebstahl oder Gerätetausch gedacht. Medium getrennt von der Kasse aufbewahren.</li>
        <li><strong>Vor dem Weiterverkauf:</strong> Nach einer Wiederherstellung gibt die Kasse den Verkauf nicht automatisch frei. Die Kontinuitätsprüfung öffnet sich automatisch. Letzten Originalbeleg bereithalten.</li>
      </ul>
    </section>

    <div v-show="!verified" class="recovery-grid">
      <section class="card" aria-labelledby="export-title" :aria-busy="busy === 'export'">
        <h3 id="export-title"><HardDriveDownload :size="20" aria-hidden="true" /> Geschützte Sicherung erstellen</h3>
        <form class="close-form" novalidate @submit.prevent="createBackup">
          <label class="field">
            <span>Zielpfad (Datei auf USB-Stick oder Laufwerk)</span>
            <input v-model="destination" class="path-input export-path" @input="exportError = undefined" type="text" autocomplete="off" spellcheck="false"
              placeholder="z. B. /media/USB/kasse.imbuss" :disabled="!!busy"
              :aria-invalid="exportTouched && !destinationPath">
          </label>
          <p v-if="exportTouched && !destinationPath" class="field-error" role="alert">Bitte einen gültigen Zielpfad eingeben.</p>
          <div class="password-row">
            <label class="field">
              <span>Passwort (mind. {{ MIN_BACKUP_PASSWORD_LENGTH }} Zeichen)</span>
              <input v-model="exportPassword" class="export-password" @input="exportError = undefined" type="password" autocomplete="new-password" :disabled="!!busy"
                :aria-invalid="exportTouched && exportPassword.length < MIN_BACKUP_PASSWORD_LENGTH">
            </label>
            <label class="field">
              <span>Passwort wiederholen</span>
              <input v-model="exportConfirm" class="export-confirm" @input="exportError = undefined" type="password" autocomplete="new-password" :disabled="!!busy"
                :aria-invalid="exportTouched && !!exportConfirm && exportPassword !== exportConfirm">
            </label>
          </div>
          <p v-if="(exportTouched || exportConfirm) && exportPasswordError" class="field-error export-password-error" role="alert">{{ exportPasswordError }}</p>
          <p class="muted">Ohne Passwort ist die Sicherung nicht lesbar. Passwort getrennt vom Medium aufbewahren.</p>
          <div v-if="openDraft" class="draft-warning" role="alert">
            <p class="warning">
              <TriangleAlert :size="18" aria-hidden="true" />
              <span v-if="openDraft.state === 'unparked'">
                Die offene Bestellung ({{ count(openDraft.itemCount, 'Artikel', 'Artikel') }}, {{ formatEuro(openDraft.totalCents) }})
                ist nicht geparkt und fehlt in dieser Sicherung. Vorher unter „Parken &amp; öffnen“ mit Namen parken.
              </span>
              <span v-else-if="openDraft.totalCents === null">
                Änderungen an der geparkten Bestellung „{{ openDraft.name }}“ fehlen in dieser Sicherung.
                Bitte zuerst {{ openDraft.itemCount ? 'Artikel hinzufügen oder den Rabatt verringern' : 'Ersatzartikel wählen' }}
                und die Bestellung unter „Parken &amp; öffnen“ aktualisieren.
              </span>
              <span v-else>
                Änderungen an der geparkten Bestellung „{{ openDraft.name }}“ ({{ count(openDraft.itemCount, 'Artikel', 'Artikel') }},
                {{ formatEuro(openDraft.totalCents) }}) sind nicht gespeichert und fehlen in dieser Sicherung. Vorher unter
                „Parken &amp; öffnen“ mit „Aktualisieren“ speichern und dann sichern.
              </span>
            </p>
            <label class="confirm-check">
              <input v-model="draftAccepted" class="draft-ack" type="checkbox" :disabled="!!busy">
              Trotzdem ohne {{ openDraft.state === 'unparked' ? 'die offene Bestellung' : `die Änderungen an „${openDraft.name}“` }} sichern
            </label>
          </div>
          <button type="submit" class="primary-button export-button" :disabled="!!busy || (exportTouched && !canExport)">
            {{ busy === 'export' ? 'Sicherung wird geschrieben …' : 'Sicherung erstellen' }}
          </button>
        </form>

        <div v-if="exportError" class="result result--fail export-error" role="alert">
          <CircleAlert :size="20" aria-hidden="true" />
          <div>
            <strong>{{ exportError.title }}</strong>
            <p>{{ exportError.message }}</p>
            <ol><li v-for="step in exportError.steps" :key="step">{{ step }}</li></ol>
          </div>
        </div>
        <div v-else-if="exported" class="result result--done export-done" role="status">
          <ShieldCheck :size="20" aria-hidden="true" />
          <div>
            <strong>Sicherung geschrieben</strong>
            <p class="export-written-path">Datei: <bdi>{{ exported.path }}</bdi></p>
            <p>Gilt erst nach erfolgreicher Prüfung als verwendbar.</p>
            <button type="button" class="secondary-button inspect-exported" :disabled="!!busy" @click="inspectExported">Diese Datei jetzt prüfen</button>
          </div>
        </div>
      </section>

      <section class="card" aria-labelledby="inspect-title" :aria-busy="busy === 'inspect' || busy === 'restore'">
        <h3 id="inspect-title"><FileCheck2 :size="20" aria-hidden="true" /> Sicherung prüfen &amp; wiederherstellen</h3>
        <form class="close-form" novalidate @submit.prevent="inspect">
          <label class="field">
            <span>Sicherungsdatei</span>
            <input v-model="source" class="path-input inspect-path" type="text" autocomplete="off" spellcheck="false"
              placeholder="z. B. /media/USB/kasse.imbuss" :disabled="!!busy">
          </label>
          <label class="field">
            <span>Passwort der Sicherung</span>
            <input ref="sourcePasswordInput" v-model="sourcePassword" class="inspect-password" type="password" autocomplete="off" :disabled="!!busy">
          </label>
          <button type="submit" class="secondary-button inspect-button" :disabled="!canInspect">
            {{ busy === 'inspect' ? 'Wird geprüft …' : 'Sicherung prüfen' }}
          </button>
        </form>

        <div v-if="inspectError" class="result result--fail inspect-error" role="alert">
          <CircleAlert :size="20" aria-hidden="true" />
          <div>
            <strong>{{ inspectError.title }}</strong>
            <p>{{ inspectError.message }}</p>
            <ol><li v-for="step in inspectError.steps" :key="step">{{ step }}</li></ol>
            <button v-if="inspectError.retrySameFile && sourcePath" type="button" class="secondary-button retry-same-file"
              :disabled="!!busy" @click="retrySameFile">Dieselbe Datei erneut prüfen</button>
          </div>
        </div>

        <div v-if="restored" class="result result--warn restore-done" role="status">
          <TriangleAlert :size="20" aria-hidden="true" />
          <div>
            <strong>Datenstand vom {{ formatViennaDateTime(restored.createdAt) }} wiederhergestellt</strong>
            <p>Verkauf bleibt gesperrt. Jetzt die Kontinuitätsprüfung durchführen und die letzte Belegnummer
              {{ restored.lastFiscalReceipt ?? '–' }} mit dem letzten Papierbeleg vergleichen.</p>
          </div>
        </div>

        <p v-if="!restored && !inspectError" class="muted restore-locked">
          Wiederherstellen ist erst nach einer erfolgreichen Prüfung dieser Datei mit Passwort möglich.
        </p>
      </section>
    </div>
    <div v-if="verified" class="recovery-grid">
      <section class="card">
        <div class="result result--done inspect-done" role="status">
          <ShieldCheck :size="20" aria-hidden="true" />
          <div><strong>Sicherung geprüft und lesbar</strong></div>
        </div>
        <dl class="balance backup-summary" aria-label="Inhalt der Sicherung">
          <div><dt>Zeitpunkt</dt><dd class="sum-created">{{ formatViennaDateTime(verified.createdAt) }}</dd></div>
          <div><dt>Kassennummer</dt><dd class="sum-register">{{ verified.registerId ?? 'Noch nicht in Betrieb' }}</dd></div>
          <div><dt>Letzter Fiskalbeleg</dt><dd class="sum-receipt">{{ verified.lastFiscalReceipt ?? 'Keiner' }}</dd></div>
          <div><dt>Verkäufe</dt><dd class="sum-sales">{{ count(verified.salesCount, 'Verkauf', 'Verkäufe') }}</dd></div>
          <div><dt>Parkbestellungen</dt><dd class="sum-parked">{{ count(verified.parkedCount, 'Bestellung', 'Bestellungen') }}</dd></div>
          <div><dt>Datenstand</dt><dd class="sum-generation">Generation {{ verified.generation }}</dd></div>
        </dl>

        <button type="button" class="secondary-button" :disabled="!!busy" @click="sourcePassword = ''; exported = undefined">Zurück zur Datensicherung</button>
      </section>
      <section class="card restore-zone">
        <h3><ArchiveRestore :size="21" /> Auf Ersatzkasse übernehmen</h3>
        <p class="warning"><TriangleAlert :size="18" aria-hidden="true" />
          Nur auf einer unbenutzten Kasse wiederherstellen. Spätere Verkäufe fehlen in dieser Sicherung. Die alte Kasse darf nicht parallel weiterlaufen.</p>
        <p v-if="draftOpen" role="alert">Zuerst die offene Bestellung klären.</p>
        <label class="confirm-check">
          <input v-model="acknowledged" class="restore-ack" type="checkbox" :disabled="!!busy">
          Ich habe Zeitpunkt, Kassennummer und letzte Belegnummer geprüft. Der Verkauf bleibt bis zur Kontinuitätsprüfung gesperrt.
        </label>
        <div v-if="confirming" class="restore-confirm" role="alertdialog" aria-labelledby="restore-confirm-title">
          <strong id="restore-confirm-title">Sicherung vom {{ formatViennaDateTime(verified.createdAt) }} jetzt wiederherstellen?</strong>
          <div class="actions">
            <button type="button" class="secondary-button restore-cancel" :disabled="!!busy" @click="confirming = false">Abbrechen</button>
            <button type="button" class="danger-button restore-confirm-button" :disabled="!canRestore" @click="restore">
              <ArchiveRestore :size="19" aria-hidden="true" /> {{ busy === 'restore' ? 'Wird wiederhergestellt …' : 'Jetzt wiederherstellen' }}
            </button>
          </div>
        </div>
        <button v-else type="button" class="danger-button restore-button" :disabled="!canRestore" @click="askRestore">
          <ArchiveRestore :size="19" aria-hidden="true" /> Wiederherstellen …
        </button>
      </section>
    </div>
  </div>
</template>

<style scoped src="../operations/operations.css"></style>
<style scoped>
.recovery-head { display: flex; align-items: center; gap: 12px; }
.recovery-title { font-size: 1.2rem; }
.info-list { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 6px; font-size: .92rem; line-height: 1.45; }
.recovery-grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; align-items: start; }
.password-row { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 10px; }
.field input.path-input { font-size: 1rem; font-weight: 600; min-width: 0; }
.field input[type="password"] { min-width: 0; }
.result p, .result ol { margin: 4px 0 0; font-size: .9rem; line-height: 1.4; }
.result ol { padding-left: 18px; }
.result--fail { background: #ffebeb; color: #942627; }
.result--done { background: #e3f6ea; color: #17603a; align-items: flex-start; }
.result--warn { background: #fff1d6; color: #7a4100; }
.result .secondary-button { margin-top: 8px; }
.draft-warning { display: flex; flex-direction: column; gap: 8px; }
.draft-warning .warning { margin: 0; }
@media (max-height: 700px) {
  .draft-warning .confirm-check, .draft-warning .warning { padding-block: 6px; }
}
.export-written-path { overflow-wrap: anywhere; font-weight: 650; }
.backup-summary dd { white-space: normal; overflow-wrap: anywhere; text-align: right; }
.restore-zone { display: flex; flex-direction: column; gap: 10px; }
.restore-confirm { display: flex; flex-direction: column; gap: 10px; padding: 12px; border: 2px solid #b42318; border-radius: 12px; background: #fff6f5; }
.inspect-done { scroll-margin-top: 32px; }
.restore-button { align-self: stretch; }
@media (max-width: 860px) {
  .recovery-grid, .password-row { grid-template-columns: 1fr; }
}
</style>
