<script setup lang="ts">
import {
  CircleCheck,
  Info,
  ListX,
  LoaderCircle,
  Printer,
  RefreshCw,
  Save,
  TriangleAlert,
  Vault,
} from '@lucide/vue'
import { computed, onMounted, reactive, ref, watch } from 'vue'
import { trimVisibleText } from '../../domain/visibleText'
import {
  DEVICE_TIMEOUT_TEXT,
  DEVICE_TIMEOUTS,
  deviceErrorText,
  isQueueUnclear,
  withTimeout,
  type DeviceConfig,
  type DeviceStorage,
  type DeviceTestResult,
} from './types'

const props = defineProps<{ storage: DeviceStorage, blockedJob?: '' | 'print' | 'drawer' }>()
const emit = defineEmits<{
  tested: [result: DeviceTestResult]
  busy: [active: boolean]
  saved: [config: DeviceConfig, tested: boolean]
  queue: [job: '' | 'print' | 'drawer']
  reset: []
  /** true = Gerätebestätigung begonnen oder aufgehoben, aber nicht abgeschlossen. */
  pending: [open: boolean]
}>()

type Busy = '' | 'load' | 'save' | 'print' | 'drawer'
type Step = 'idle' | 'check' | 'failed' | 'unclear' | 'ok'

const busy = ref<Busy>('')
watch(busy, value => emit('busy', !!value), { flush: 'sync' })
const loadError = ref('')
const saveError = ref('')
const saveNotice = ref('')
const printers = ref<string[]>([])
const saved = ref<DeviceConfig>({ printer: null, drawerEnabled: false })
const draft = reactive<DeviceConfig>({ printer: null, drawerEnabled: false })
const loaded = ref(false)

const printStep = ref<Step>('idle')
const printError = ref('')
const drawerStep = ref<Step>('idle')
const drawerError = ref('')
/** Unklarer Geräteauftrag: weitere Tests bis zur Bestätigung der leeren Warteschlange gesperrt. */
const unclear = ref<'' | 'print' | 'drawer'>(props.blockedJob ?? '')
const unclearText = ref('')
/** Bestätigung wurde in dieser Sitzung aufgehoben und noch nicht wieder vollständig erteilt. */
const confirmationOpen = ref(false)

const PRINT_HELP = [
  'Drucker eingeschaltet, Deckel geschlossen, Papierrolle eingelegt (bedruckbare Seite nach außen)',
  'Kabel bzw. Netzwerk verbunden; in Windows unter „Drucker & Scanner“ nicht als „Offline“ markiert',
  'Richtiger Drucker gewählt? Sonst unter „1 Bondrucker wählen“ den passenden wählen und speichern',
]
const DRAWER_HELP = [
  'Ladenkabel steckt im Lade-Anschluss des Bondruckers (meist „DK“ oder „Drawer“)',
  'Schloss der Lade steht auf Betrieb, nicht auf Gesperrt',
  'Bondrucker ist eingeschaltet und der Testbon hat funktioniert',
]

/** Gerätenamen kommen vom Betriebssystem: nur sichtbare, eindeutige Namen anzeigen. */
function cleanPrinters(list: unknown): string[] {
  if (!Array.isArray(list)) return []
  const names = list.map(name => (typeof name === 'string' ? trimVisibleText(name) : null))
  return [...new Set(names.filter((name): name is string => !!name))]
}

function cleanConfig(config: unknown): DeviceConfig {
  const value = (config ?? {}) as Partial<DeviceConfig>
  return {
    printer: typeof value.printer === 'string' ? trimVisibleText(value.printer) : null,
    drawerEnabled: value.drawerEnabled === true,
  }
}

function reason(error: unknown, fallback: string): string {
  return trimVisibleText(deviceErrorText(error)) ?? fallback
}

const dirty = computed(() => draft.printer !== saved.value.printer || draft.drawerEnabled !== saved.value.drawerEnabled)
const savedMissing = computed(() => !!saved.value.printer && !printers.value.includes(saved.value.printer))
/** Auch ein gerade nicht gefundener, gespeicherter Drucker bleibt sichtbar. */
const choices = computed(() => savedMissing.value ? [...printers.value, saved.value.printer!] : printers.value)
const canTest = computed(() => loaded.value && !dirty.value && !!saved.value.printer && !savedMissing.value && !busy.value && !unclear.value)
const drawerNeeded = computed(() => saved.value.drawerEnabled)
const passed = computed(() => printStep.value === 'ok' && (!drawerNeeded.value || drawerStep.value === 'ok'))
const pending = computed(() => confirmationOpen.value || !!unclear.value)
watch(pending, value => emit('pending', value), { immediate: !!unclear.value })

/** Hebt die gespeicherte Gerätebestätigung auf; sie gilt erst nach vollständigem Test wieder. */
function revoke(): void {
  confirmationOpen.value = true
  emit('reset')
}

function resetTests(): void {
  revoke()
  // Ein unklarer Auftrag bleibt gesperrt, bis die Warteschlange bestätigt ist.
  printStep.value = unclear.value === 'print' ? 'unclear' : 'idle'
  printError.value = ''
  drawerStep.value = unclear.value === 'drawer' ? 'unclear' : 'idle'
  drawerError.value = ''
}

async function load(): Promise<void> {
  if (busy.value) return
  busy.value = 'load'
  loadError.value = ''
  try {
    const [list, config, tested] = await withTimeout(
      Promise.all([props.storage.listPrinters(), props.storage.getDeviceConfig(), props.storage.getDeviceTested()]),
      DEVICE_TIMEOUTS.list,
      DEVICE_TIMEOUT_TEXT.list,
    )
    printers.value = cleanPrinters(list)
    const next = cleanConfig(config)
    // Ungespeicherte Auswahl bleibt beim Aktualisieren der Liste erhalten.
    const keepDraft = loaded.value && dirty.value
    const changed = loaded.value && (saved.value.printer !== next.printer || saved.value.drawerEnabled !== next.drawerEnabled)
    saved.value = next
    emit('saved', next, tested === true && !savedMissing.value && !changed && !pending.value)
    if (!keepDraft) Object.assign(draft, next)
    loaded.value = true
    // Fehlt der gespeicherte Drucker, gilt die bisherige Bestätigung nicht mehr.
    if (changed || savedMissing.value || unclear.value) {
      resetTests()
      await withTimeout(props.storage.setDeviceTested(next, false), DEVICE_TIMEOUTS.save, DEVICE_TIMEOUT_TEXT.save)
    }
  } catch (error) {
    loadError.value = reason(error, 'Geräteliste konnte nicht gelesen werden.')
  } finally {
    busy.value = ''
  }
}

function choose(name: string): void {
  if (busy.value || unclear.value) return
  draft.printer = name
  saveNotice.value = ''
  saveError.value = ''
}

async function save(): Promise<void> {
  if (busy.value || unclear.value || !dirty.value) return
  if (!draft.printer) {
    saveError.value = 'Bitte zuerst einen Bondrucker wählen.'
    return
  }
  busy.value = 'save'
  saveError.value = ''
  saveNotice.value = ''
  const config: DeviceConfig = { printer: draft.printer, drawerEnabled: draft.drawerEnabled }
  try {
    await withTimeout(props.storage.saveDeviceConfig(config), DEVICE_TIMEOUTS.save, DEVICE_TIMEOUT_TEXT.save)
    saved.value = config
    emit('saved', config, false)
    resetTests()
    saveNotice.value = savedMissing.value
      ? 'Gespeichert. Der Drucker meldet sich gerade nicht: verbinden und „Liste aktualisieren“ tippen.'
      : 'Gespeichert. Jetzt den Testbon drucken.'
  } catch (error) {
    // Bei ausbleibender Antwort ist offen, welche Einstellung gilt: Bestätigung aufheben.
    if (isQueueUnclear(error)) resetTests()
    saveError.value = isQueueUnclear(error)
      ? reason(error, DEVICE_TIMEOUT_TEXT.save)
      : `${reason(error, 'Einstellung wurde nicht gespeichert.')} Die bisherige Einstellung bleibt aktiv.`
  } finally {
    busy.value = ''
  }
}

function discard(): void {
  if (busy.value) return
  Object.assign(draft, saved.value)
  saveError.value = ''
}

/** Unklarer Auftrag: nie automatisch wiederholen, Bedienung bleibt frei. */
function markUnclear(kind: 'print' | 'drawer', error: unknown): void {
  unclear.value = kind
  emit('queue', kind)
  unclearText.value = reason(error, DEVICE_TIMEOUT_TEXT[kind])
  if (kind === 'print') printStep.value = 'unclear'
  else drawerStep.value = 'unclear'
}

async function testPrint(): Promise<void> {
  if (!canTest.value || printStep.value === 'check') return
  revoke()
  busy.value = 'print'
  printError.value = ''
  drawerStep.value = 'idle'
  drawerError.value = ''
  try {
    await withTimeout(props.storage.testPrinter(), DEVICE_TIMEOUTS.print, DEVICE_TIMEOUT_TEXT.print)
    printStep.value = 'check'
  } catch (error) {
    if (isQueueUnclear(error)) markUnclear('print', error)
    else {
      printStep.value = 'failed'
      printError.value = reason(error, 'Der Drucker hat den Testbon nicht angenommen.')
    }
  } finally {
    busy.value = ''
  }
}

function confirmPrint(ok: boolean): void {
  if (printStep.value !== 'check' || busy.value) return
  if (ok) {
    printStep.value = 'ok'
    void report()
  } else {
    printStep.value = 'failed'
    printError.value = 'Testbon nicht oder nicht lesbar gedruckt.'
  }
}

async function testDrawer(): Promise<void> {
  if (!canTest.value || printStep.value !== 'ok' || !drawerNeeded.value || drawerStep.value === 'check') return
  revoke()
  busy.value = 'drawer'
  drawerError.value = ''
  try {
    await withTimeout(props.storage.openDrawer(true), DEVICE_TIMEOUTS.drawer, DEVICE_TIMEOUT_TEXT.drawer)
    drawerStep.value = 'check'
  } catch (error) {
    if (isQueueUnclear(error)) markUnclear('drawer', error)
    else {
      drawerStep.value = 'failed'
      drawerError.value = reason(error, 'Die Kassenlade hat nicht reagiert.')
    }
  } finally {
    busy.value = ''
  }
}

function confirmDrawer(ok: boolean): void {
  if (drawerStep.value !== 'check' || busy.value) return
  if (ok) {
    drawerStep.value = 'ok'
    void report()
  } else {
    drawerStep.value = 'failed'
    drawerError.value = 'Die Lade ist nicht aufgesprungen.'
  }
}

/** Erst nach ausdrücklicher Prüfung der Windows-Warteschlange wieder testen. */
function confirmQueueClear(): void {
  if (!unclear.value || busy.value) return
  if (unclear.value === 'print') {
    printStep.value = 'failed'
    printError.value = 'Letzter Testbon unklar. Nur drucken, wenn die Warteschlange leer ist.'
  } else {
    drawerStep.value = 'failed'
    drawerError.value = 'Letzte Ladenöffnung unklar. Nur öffnen, wenn die Warteschlange leer ist.'
  }
  unclear.value = ''
  emit('queue', '')
  unclearText.value = ''
}

/** Erst nach ausdrücklicher Bestätigung von Papier und ggf. Lade. */
async function report(): Promise<void> {
  if (!passed.value || !saved.value.printer || unclear.value) return
  busy.value = 'save'
  saveNotice.value = saveError.value = ''
  try {
    await withTimeout(props.storage.setDeviceTested(saved.value, true), DEVICE_TIMEOUTS.save, DEVICE_TIMEOUT_TEXT.save)
    confirmationOpen.value = false
    emit('tested', { printer: saved.value.printer, drawer: drawerNeeded.value ? 'confirmed' : 'none' })
  } catch (error) {
    resetTests()
    saveError.value = reason(error, 'Gerätetest konnte nicht gespeichert werden. Bitte erneut prüfen.')
  } finally {
    busy.value = ''
  }
}

onMounted(load)
</script>

<template>
  <section class="devices" aria-labelledby="devices-title" :aria-busy="busy !== ''">
    <header class="dv-head">
      <div>
        <h3 id="devices-title">Drucker und Kassenlade</h3>
        <p class="dv-muted">Bondrucker wählen, Testbon drucken und die Lade prüfen. Dabei wird nichts gebucht.</p>
      </div>
      <button type="button" class="dv-secondary dv-refresh" :disabled="busy !== ''" @click="load">
        <RefreshCw :size="20" aria-hidden="true" :class="{ spin: busy === 'load' }" />
        Liste aktualisieren
      </button>
    </header>

    <div v-if="loadError" class="dv-alert" role="alert">
      <TriangleAlert :size="22" aria-hidden="true" />
      <div>
        <strong>Geräte konnten nicht geladen werden</strong>
        <p>{{ loadError }}</p>
        <p>Kasse einmal neu starten. Hilft das nicht, Druckerdienst in Windows prüfen.</p>
      </div>
    </div>

    <p v-if="!loaded && !loadError" class="dv-muted dv-loading" role="status">
      <LoaderCircle :size="20" class="spin" aria-hidden="true" /> Drucker werden gesucht …
    </p>

    <div v-if="unclear" class="dv-alert dv-unclear" role="alert">
      <ListX :size="22" aria-hidden="true" />
      <div>
        <strong>{{ unclear === 'print' ? 'Testbon unklar: Windows-Warteschlange prüfen' : 'Ladenöffnung unklar: Windows-Warteschlange prüfen' }}</strong>
        <p>{{ unclearText }}</p>
        <p>
          Der Auftrag kann noch in Windows warten und später ausgeführt werden.
          Die Kasse wiederholt ihn nicht. Ein weiterer Versuch ist gesperrt, bis die Warteschlange leer ist.
        </p>
        <ol>
          <li>In Windows „Einstellungen → Drucker und Scanner“ öffnen, <bdi>{{ saved.printer }}</bdi> wählen, „Druckwarteschlange öffnen“</li>
          <li>Den ausstehenden Geräteauftrag der Kasse auswählen und „Abbrechen“ wählen</li>
          <li>Warten, bis die Liste leer ist. Bleibt ein Auftrag stehen, Leitung informieren und die Lade beaufsichtigen</li>
        </ol>
        <div class="dv-actions">
          <button type="button" class="dv-primary dv-queue-ok" :disabled="busy !== ''" @click="confirmQueueClear">
            Warteschlange geprüft und leer
          </button>
        </div>
      </div>
    </div>

    <div v-if="loaded" class="dv-grid">
      <section class="dv-card" aria-labelledby="dv-choose">
        <h4 id="dv-choose"><span class="dv-no">1</span> Bondrucker wählen</h4>
        <p v-if="!choices.length" class="dv-alert dv-alert--soft" role="status">
          Kein Drucker gefunden. Drucker einschalten, Kabel prüfen, in Windows einrichten und dann „Liste aktualisieren“ tippen.
        </p>
        <div v-else class="dv-printers" role="radiogroup" aria-label="Bondrucker">
          <button
            v-for="name in choices"
            :key="name"
            type="button"
            role="radio"
            class="dv-printer"
            :aria-checked="draft.printer === name"
            :disabled="busy !== '' || !!unclear"
            @click="choose(name)"
          >
            <Printer :size="22" aria-hidden="true" />
            <span class="dv-printer-name"><bdi>{{ name }}</bdi></span>
            <small v-if="name === saved.printer && savedMissing" class="dv-missing">nicht gefunden</small>
            <small v-else-if="name === saved.printer">gespeichert</small>
          </button>
        </div>
        <p v-if="savedMissing" class="dv-alert dv-alert--soft" role="status">
          Der gespeicherte Drucker meldet sich gerade nicht. Einschalten, verbinden und „Liste aktualisieren“ tippen.
        </p>

        <label class="dv-toggle">
          <input v-model="draft.drawerEnabled" type="checkbox" :disabled="busy !== '' || !!unclear" @change="saveNotice = ''">
          <span>
            <strong>Kassenlade am Bondrucker angeschlossen</strong>
            <small>Die Lade öffnet sich dann über den Drucker.</small>
          </span>
        </label>

        <p v-if="saveError" class="dv-error" role="alert">{{ saveError }}</p>
        <p v-else-if="saveNotice" class="dv-ok" role="status">{{ saveNotice }}</p>
        <div class="dv-actions">
          <button v-if="dirty" type="button" class="dv-secondary" :disabled="busy !== ''" @click="discard">Verwerfen</button>
          <button type="button" class="dv-primary dv-save" :disabled="busy !== '' || !!unclear || !dirty" @click="save">
            <LoaderCircle v-if="busy === 'save'" :size="20" class="spin" aria-hidden="true" />
            <Save v-else :size="20" aria-hidden="true" />
            {{ busy === 'save' ? 'Wird gespeichert …' : 'Speichern' }}
          </button>
        </div>
      </section>

      <div class="dv-column">
        <section class="dv-card" aria-labelledby="dv-print">
          <h4 id="dv-print">
            <span class="dv-no">2</span> Testbon
            <CircleCheck v-if="printStep === 'ok'" class="dv-done" :size="22" aria-label="bestätigt" />
          </h4>
          <p v-if="dirty" class="dv-muted">Erst die Auswahl speichern, dann testen.</p>
          <p v-else-if="!saved.printer" class="dv-muted">Erst einen Bondrucker wählen und speichern.</p>
          <p v-else-if="savedMissing" class="dv-muted dv-print-missing">Drucker nicht gefunden. Erst wieder verbinden und „Liste aktualisieren“ tippen.</p>

          <template v-if="printStep === 'check'">
            <p class="dv-question" role="status">Liegt der Testbon vollständig und lesbar im Drucker, mit Umlauten und QR-Code?</p>
            <div class="dv-actions">
              <button type="button" class="dv-secondary dv-print-no" @click="confirmPrint(false)">Nicht gedruckt</button>
              <button type="button" class="dv-primary dv-print-yes" @click="confirmPrint(true)">Ausdruck vollständig</button>
            </div>
          </template>
          <template v-else>
            <div v-if="printStep === 'failed'" class="dv-alert" role="alert">
              <TriangleAlert :size="22" aria-hidden="true" />
              <div>
                <strong>{{ printError }}</strong>
                <ul><li v-for="tip in PRINT_HELP" :key="tip">{{ tip }}</li></ul>
                <p>Danach erneut drucken. Ein Testbon bucht nichts und erzeugt keinen Beleg.</p>
              </div>
            </div>
            <p v-else-if="printStep === 'unclear'" class="dv-muted">Gesperrt, bis die Warteschlange geprüft ist.</p>
            <p v-else-if="printStep === 'ok'" class="dv-ok" role="status">Testbon bestätigt.</p>
            <div class="dv-actions">
              <button
                type="button"
                class="dv-primary dv-test-print"
                :class="{ 'dv-secondary': printStep === 'ok' }"
                :disabled="!canTest"
                @click="testPrint"
              >
                <LoaderCircle v-if="busy === 'print'" :size="20" class="spin" aria-hidden="true" />
                <Printer v-else :size="20" aria-hidden="true" />
                {{ busy === 'print' ? 'Druckt …' : printStep === 'idle' ? 'Testbon drucken' : 'Testbon erneut drucken' }}
              </button>
            </div>
          </template>
        </section>

        <section class="dv-card" aria-labelledby="dv-drawer">
          <h4 id="dv-drawer">
            <span class="dv-no">3</span> Kassenlade
            <CircleCheck v-if="drawerStep === 'ok'" class="dv-done" :size="22" aria-label="bestätigt" />
          </h4>
          <p v-if="!drawerNeeded" class="dv-muted">Keine Kassenlade eingerichtet. Dieser Test entfällt.</p>
          <template v-else-if="drawerStep === 'check'">
            <p class="dv-question" role="status">Ist die Lade tatsächlich aufgesprungen? Danach wieder schließen.</p>
            <div class="dv-actions">
              <button type="button" class="dv-secondary dv-drawer-no" @click="confirmDrawer(false)">Nicht geöffnet</button>
              <button type="button" class="dv-primary dv-drawer-yes" @click="confirmDrawer(true)">Lade ist offen</button>
            </div>
          </template>
          <template v-else>
            <p v-if="printStep !== 'ok'" class="dv-muted">Nach bestätigtem Testbon verfügbar.</p>
            <p v-else-if="drawerStep === 'idle'" class="dv-question dv-drawer-due">
              Jetzt die Lade testen. Ohne bestätigten Ladentest bietet die Kasse nach Barverkäufen kein „Lade öffnen“ an.
            </p>
            <div v-if="drawerStep === 'failed'" class="dv-alert" role="alert">
              <TriangleAlert :size="22" aria-hidden="true" />
              <div>
                <strong>{{ drawerError }}</strong>
                <ul><li v-for="tip in DRAWER_HELP" :key="tip">{{ tip }}</li></ul>
                <p>Danach erneut öffnen. Der Ladentest bucht nichts.</p>
              </div>
            </div>
            <p v-else-if="drawerStep === 'unclear'" class="dv-muted">Gesperrt, bis die Warteschlange geprüft ist.</p>
            <p v-else-if="drawerStep === 'ok'" class="dv-ok" role="status">Öffnung bestätigt.</p>
            <div class="dv-actions">
              <button
                type="button"
                class="dv-primary dv-test-drawer"
                :class="{ 'dv-secondary': drawerStep === 'ok' }"
                :disabled="!canTest || printStep !== 'ok'"
                @click="testDrawer"
              >
                <LoaderCircle v-if="busy === 'drawer'" :size="20" class="spin" aria-hidden="true" />
                <Vault v-else :size="20" aria-hidden="true" />
                {{ busy === 'drawer' ? 'Öffnet …' : drawerStep === 'idle' ? 'Lade öffnen' : 'Lade erneut öffnen' }}
              </button>
            </div>
          </template>
        </section>

        <p v-if="passed && !pending" class="dv-passed" role="status">
          <CircleCheck :size="22" aria-hidden="true" />
          Gerätetest bestanden{{ drawerNeeded ? ': Testbon und Lade bestätigt.' : ': Testbon bestätigt.' }}
        </p>
        <p v-else-if="pending && saved.printer" class="dv-pending" role="status">
          <TriangleAlert :size="22" aria-hidden="true" />
          Gerätetest nicht abgeschlossen. Bis {{ drawerNeeded ? 'Testbon und Lade' : 'der Testbon' }} bestätigt
          {{ drawerNeeded ? 'sind' : 'ist' }}, gilt das Gerät als ungeprüft{{ drawerNeeded ? ' und die Kasse bietet kein „Lade öffnen“ an' : '' }}.
        </p>
      </div>
    </div>

    <aside class="dv-info" aria-labelledby="dv-info-title">
      <Info :size="22" aria-hidden="true" />
      <div>
        <strong id="dv-info-title">Kundenbelege gehen über den Windows-Druckdialog</strong>
        <p>
          Belege, Küchenbons und Sonderbelege öffnen den Systemdruckdialog. <strong>Vor jedem Druck</strong> dort prüfen,
          dass der Bondrucker gewählt ist, Papier 80 mm, Ränder „Keine“ und Kopf- und Fußzeilen aus. Die Auswahl im Dialog
          kann sich ändern, etwa nach einem Windows-Update oder neuem Standarddrucker. Die Einstellung hier gilt nur für
          Testbon und Kassenlade.
        </p>
      </div>
    </aside>
  </section>
</template>

<style scoped>
.devices {
  --ink: #122840;
  --muted: #53687f;
  --line: #dde4ed;
  --primary: #175cd3;
  box-sizing: border-box;
  display: flex;
  flex-direction: column;
  gap: 12px;
  color: var(--ink);
  font: 1rem/1.45 'DM Sans Variable', system-ui, sans-serif;
}
.devices *, .devices *::before, .devices *::after { box-sizing: border-box; }
h3, h4, p, ul { margin: 0; }
h3 { font-size: 1.2rem; }
h4 { display: flex; align-items: center; gap: 10px; font-size: 1.05rem; }
button { font: inherit; cursor: pointer; }
button:focus-visible, input:focus-visible { outline: 3px solid #f5a524; outline-offset: 2px; }
button:disabled { cursor: not-allowed; }

.dv-head { display: flex; align-items: center; gap: 12px; }
.dv-head > div { margin-right: auto; min-width: 0; }
.dv-muted { color: var(--muted); }
.dv-loading { display: flex; align-items: center; gap: 8px; }

.dv-grid { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 12px; align-items: start; }
.dv-column { display: flex; flex-direction: column; gap: 12px; min-width: 0; }
.dv-card {
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
  padding: 14px 16px;
  border: 1px solid var(--line);
  border-radius: 14px;
  background: white;
}
.dv-no {
  display: grid;
  place-items: center;
  flex: 0 0 28px;
  height: 28px;
  border-radius: 50%;
  background: #e0eaff;
  color: #1849a9;
  font-size: .95rem;
}
.dv-done { margin-left: auto; color: #1f8a4c; }

.dv-printers { display: flex; flex-direction: column; gap: 8px; max-height: 196px; overflow-y: auto; padding: 2px; }
.dv-printer {
  display: flex;
  align-items: center;
  gap: 10px;
  min-height: 56px;
  padding: 8px 12px;
  border: 2px solid var(--line);
  border-radius: 12px;
  background: white;
  color: var(--ink);
  text-align: left;
}
.dv-printer[aria-checked="true"] { border-color: var(--primary); background: #eef4ff; }
.dv-printer-name { flex: 1; min-width: 0; font-weight: 700; overflow-wrap: anywhere; }
.dv-printer small { color: #17603a; font-weight: 700; white-space: nowrap; }
.dv-printer small.dv-missing { color: #942627; }

.dv-toggle { display: flex; align-items: center; gap: 12px; min-height: 56px; cursor: pointer; }
.dv-toggle input { flex: 0 0 26px; height: 26px; margin: 0; }
.dv-toggle span { display: flex; flex-direction: column; }
.dv-toggle small { color: var(--muted); }

.dv-actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 10px; }
.dv-primary, .dv-secondary {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  min-height: 52px;
  padding: 0 18px;
  border-radius: 12px;
  font-weight: 750;
}
.dv-primary { border: 0; background: var(--primary); color: white; }
.dv-secondary { border: 1px solid #b7c4d3; background: white; color: var(--ink); }
.dv-primary:disabled, .dv-secondary:disabled { background: #dce5ef; color: #465e78; border-color: transparent; }
.dv-refresh { white-space: nowrap; }

.dv-alert {
  display: flex;
  gap: 10px;
  padding: 12px;
  border-radius: 12px;
  background: #ffebeb;
  color: #7c1f20;
}
.dv-alert svg { flex: 0 0 auto; margin-top: 2px; }
.dv-alert ul, .dv-alert ol { margin: 6px 0; padding-left: 20px; }
.dv-alert > div { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
.dv-unclear { border: 2px solid #c4320a; background: #fff4ed; color: #7a2709; }
.dv-unclear .dv-actions { justify-content: flex-start; }
.dv-alert--soft { background: #fff1d6; color: #6b3900; }
.dv-error { color: #942627; font-weight: 650; }
.dv-ok { color: #17603a; font-weight: 700; }
.dv-question { padding: 10px 12px; border-radius: 10px; background: #fff1d6; color: #6b3900; font-weight: 650; }
.dv-passed {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 14px;
  border-radius: 12px;
  background: #e3f6ea;
  color: #17603a;
  font-weight: 750;
}
.dv-pending {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  padding: 12px 14px;
  border-radius: 12px;
  background: #fff1d6;
  color: #6b3900;
  font-weight: 650;
}
.dv-pending svg { flex: 0 0 auto; margin-top: 2px; }
.dv-info {
  display: flex;
  gap: 10px;
  padding: 12px 14px;
  border-radius: 12px;
  background: #e8eef6;
  color: #233c57;
}
.dv-info svg { flex: 0 0 auto; margin-top: 2px; }

.spin { animation: dv-spin 1s linear infinite; }
@keyframes dv-spin { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
@media (max-width: 760px) { .dv-grid { grid-template-columns: minmax(0, 1fr); } }
</style>
