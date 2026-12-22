<script setup lang="ts">
import {
  ArrowRight,
  Building2,
  Circle,
  CircleCheck,
  CirclePlay,
  Clock3,
  HardDriveDownload,
  LayoutGrid,
  Lock,
  Printer,
  ShieldCheck,
  X,
} from '@lucide/vue'
import { computed, ref, watch } from 'vue'

export type SetupTarget = 'business' | 'catalog' | 'devices' | 'shift' | 'fiscal' | 'backup'
type StepId = Exclude<SetupTarget, 'backup'>

const props = defineProps<{
  /** Erledigte Schritte, z. B. ['business', 'catalog']. Unbekannte Einträge werden ignoriert. */
  completed: string[]
  /**
   * Demokasse: Belege sind Übungsbelege, kein Echtbetrieb. Nur dann wird der
   * Probelauf angeboten; ohne bestätigten Demomodus gilt jede Buchung als echt.
   */
  demo: boolean
}>()

const emit = defineEmits<{
  navigate: [target: SetupTarget]
  dismiss: []
}>()

type Step = {
  id: StepId
  title: string
  summary: string
  where: string
  action: string
  tasks: string[]
  icon: typeof Building2
}

/*
 * Die Führung verweist nur auf die vorhandenen Bereiche (Belegkopf, Artikelverwaltung,
 * Geräte, Schicht, RKSV). Sie speichert selbst nichts und gibt niemals den Echtbetrieb frei:
 * das entscheidet ausschließlich die RKSV-Prüfung der Kasse.
 */
const STEPS: Step[] = [
  {
    id: 'business',
    title: 'Betriebsdaten und Belegkopf',
    summary: 'Betriebsname, Anschrift und Kassennummer für neue Belege.',
    where: 'Schicht → Belegkopf',
    action: 'Belegkopf öffnen',
    icon: Building2,
    tasks: [
      'Firmenname und Standort des Stands eintragen, so wie sie auf dem Beleg stehen sollen',
      'Vollständige Anschrift prüfen',
      'Kassennummer eintragen und Belegkopf speichern',
    ],
  },
  {
    id: 'catalog',
    title: 'Sortiment und Kassentasten',
    summary: 'Artikel, Preise, Steuersätze und die Tastenbelegung.',
    where: 'Sortiment',
    action: 'Artikelverwaltung öffnen',
    icon: LayoutGrid,
    tasks: [
      'Warengruppen anlegen, z. B. Würstel, Beilagen, Getränke',
      'Artikel mit Bruttopreis und Steuersatz erfassen und die Steuersätze fachlich prüfen lassen',
      'Beilagen und Extras zuordnen, Tastenfarben und Reihenfolge für den Mittagsansturm ordnen',
      'Änderungen speichern und auf der Kasse kontrollieren',
    ],
  },
  {
    id: 'devices',
    title: 'Drucker und Kassenlade',
    summary: 'Bondrucker und Lade vor dem ersten Gast prüfen.',
    where: 'Schicht → Geräte',
    action: 'Gerätetest öffnen',
    icon: Printer,
    tasks: [
      'Bondrucker einschalten, Papierrolle einlegen und als Drucker auswählen',
      'Testbon drucken und prüfen. Text, Umlaute und QR-Code müssen gut lesbar sein',
      'Kassenlade per Testöffnung prüfen und wieder schließen',
      'Bei Druckfehlern zuerst Warteschlange prüfen, dann denselben Beleg erneut drucken',
    ],
  },
  {
    id: 'shift',
    title: 'Probelauf',
    summary: 'Einmal einen kompletten Ablauf durchspielen.',
    where: 'Schicht',
    action: 'Schicht öffnen',
    icon: CirclePlay,
    tasks: [
      'Schicht mit gezähltem Wechselgeld öffnen',
      'Einige Bestellungen mit Beilagen und Rabatt aufnehmen',
      'Bar, mit Karte und geteilt kassieren',
      'Einen Verkauf stornieren und einen Beleg nachdrucken',
      'Kassensturz zählen, Tagesbericht prüfen und Schicht schließen',
    ],
  },
  {
    id: 'fiscal',
    title: 'RKSV-Inbetriebnahme',
    summary: 'Signatur, Startbeleg und Meldung bei FinanzOnline.',
    where: 'Schicht → RKSV',
    action: 'RKSV-Bereich öffnen',
    icon: ShieldCheck,
    tasks: [
      'Betriebsdaten und Kassen-ID festlegen',
      'In Schritt 2 die A-Trust-Karten-PIN eingeben (4 oder 6 Ziffern) und „PIN speichern und prüfen“ wählen',
      'Bei „nur für diese Sitzung“ nach jedem Neustart die PIN unter Schicht → RKSV erneut eingeben',
      'Signaturgerät prüfen und AES-Schlüssel erzeugen',
      'Startbeleg erstellen, ausdrucken und aufbewahren',
      'Kasse und Signatureinheit bei FinanzOnline registrieren',
      'Startbeleg mit der BMF-Belegcheck-App prüfen und das Ergebnis bestätigen',
    ],
  },
]

/** Probelauf mit Testverkäufen nur auf der Demokasse, sonst entstehen echte Umsätze. */
const trialAvailable = computed(() => props.demo === true)
const applies = (id: StepId) => id !== 'shift' || trialAvailable.value
const required = computed(() => STEPS.filter(step => applies(step.id)))
const done = computed(() => new Set(props.completed.filter(id => required.value.some(step => step.id === id))))
const doneCount = computed(() => done.value.size)
const allDone = computed(() => doneCount.value === required.value.length)
const fresh = computed(() => doneCount.value === 0)
const nextStep = computed(() => required.value.find(step => !done.value.has(step.id)))
const selectedId = ref<StepId>(nextStep.value?.id ?? 'business')
const selected = computed(() => STEPS.find(step => step.id === selectedId.value) ?? STEPS[0]!)

// Ist der gewählte Schritt inzwischen erledigt, springt die Führung zum nächsten offenen.
watch(nextStep, (next, previous) => {
  if (next && next.id !== previous?.id && done.value.has(selectedId.value)) selectedId.value = next.id
})

function status(id: StepId): 'done' | 'next' | 'open' | 'skip' {
  if (!applies(id)) return 'skip'
  if (done.value.has(id)) return 'done'
  return nextStep.value?.id === id ? 'next' : 'open'
}

const STATUS_TEXT = { done: 'Erledigt', next: 'Als Nächstes', open: 'Offen', skip: 'Nur Demokasse' } as const

/** Nie zum Probelauf führen, wenn kein bestätigter Demomodus vorliegt. */
function go(id: StepId): void {
  if (!applies(id)) return
  emit('navigate', id)
}
</script>

<template>
  <section class="setup-guide" role="dialog" aria-modal="true" aria-labelledby="setup-guide-title">
    <header class="sg-head">
      <div class="sg-title">
        <h1 id="setup-guide-title">Ersteinrichtung</h1>
        <p class="sg-progress-text">{{ doneCount }} von {{ required.length }} Schritten erledigt</p>
      </div>
      <div
        class="sg-progress"
        role="progressbar"
        aria-label="Fortschritt der Ersteinrichtung"
        aria-valuemin="0"
        :aria-valuemax="required.length"
        :aria-valuenow="doneCount"
      >
        <span :style="{ width: `${(doneCount / required.length) * 100}%` }" />
      </div>
      <button type="button" class="sg-later" @click="emit('dismiss')">
        <component :is="fresh ? X : Clock3" :size="20" aria-hidden="true" />
        {{ fresh ? 'Schließen' : 'Später fortsetzen' }}
      </button>
    </header>

    <div class="sg-body">
      <nav class="sg-steps" aria-label="Schritte der Ersteinrichtung">
        <ol>
          <li v-for="(step, index) in STEPS" :key="step.id">
            <button
              type="button"
              class="sg-step"
              :class="[`sg-step--${status(step.id)}`, { 'sg-step--selected': selectedId === step.id }]"
              :data-step="step.id"
              :aria-current="selectedId === step.id ? 'step' : undefined"
              @click="selectedId = step.id"
            >
              <span class="sg-step-mark" aria-hidden="true">
                <CircleCheck v-if="status(step.id) === 'done'" :size="24" />
                <span v-else class="sg-step-no">{{ index + 1 }}</span>
              </span>
              <span class="sg-step-text">
                <strong>{{ step.title }}</strong>
                <small>{{ STATUS_TEXT[status(step.id)] }}</small>
              </span>
            </button>
          </li>
        </ol>

        <button type="button" class="sg-restore" @click="emit('navigate', 'backup')">
          <HardDriveDownload :size="22" aria-hidden="true" />
          <span>
            <strong>Ersatzgerät?</strong>
            <small>Aus geschützter Sicherung wiederherstellen</small>
          </span>
        </button>
      </nav>

      <div class="sg-main">
        <p v-if="demo" class="sg-banner sg-banner--demo">
          <CirclePlay :size="20" aria-hidden="true" />
          <span><strong>Demokasse:</strong> Hier entstehen nur Übungsbelege. Den Probelauf vor der RKSV-Inbetriebnahme abschließen.</span>
        </p>
        <p v-else class="sg-banner sg-banner--live" role="note">
          <ShieldCheck :size="20" aria-hidden="true" />
          <span>
            <strong>Kein bestätigter Demomodus.</strong> Im Echtbetrieb ist jeder reguläre Verkauf ein echter Umsatz mit Beleg und zählt im Tagesbericht.
            Einen Probelauf mit Testverkäufen gibt es nur auf einer Demokasse.
          </span>
        </p>

        <p v-if="fresh" class="sg-intro">
          Willkommen! In {{ required.length === 5 ? 'fünf' : 'vier' }} Schritten wird der Stand startklar. Die Kasse arbeitet offline. Für die Registrierung ist Internet nötig.
          Weiter geht es jederzeit unter „Schicht → Ersteinrichtung“. Wird ein defektes Gerät ersetzt,
          bitte zuerst die Sicherung wiederherstellen statt neu einzurichten.
        </p>

        <article class="sg-card" :aria-labelledby="`sg-step-${selected.id}`">
          <div class="sg-card-head">
            <span class="sg-card-icon" aria-hidden="true"><component :is="selected.icon" :size="28" /></span>
            <div>
              <h2 :id="`sg-step-${selected.id}`">{{ selected.title }}</h2>
              <p>{{ status(selected.id) === 'skip' ? 'Der Probelauf ist hier gesperrt.' : selected.summary }}</p>
            </div>
            <span class="sg-badge" :class="`sg-badge--${status(selected.id)}`">
              <CircleCheck v-if="status(selected.id) === 'done'" :size="18" aria-hidden="true" />
              <Circle v-else :size="18" aria-hidden="true" />
              {{ STATUS_TEXT[status(selected.id)] }}
            </span>
          </div>

          <div v-if="status(selected.id) === 'skip'" class="sg-note sg-note--live" role="note">
            <p><strong>Kein Probelauf auf dieser Kasse.</strong></p>
            <p>
              Im Echtbetrieb wird jeder reguläre Verkauf als echter Umsatz gebucht. Auch Stornos bleiben im Tagesbericht. Bitte keine Übungsverkäufe buchen.
            </p>
            <p>Geübt wird auf einer separaten Demokasse. Drucker und Lade lassen sich hier ohne Buchung unter „Geräte“ prüfen.</p>
          </div>
          <ul v-else class="sg-tasks">
            <li v-for="task in selected.tasks" :key="task">{{ task }}</li>
          </ul>

          <details v-if="selected.id === 'fiscal'" class="sg-pin-info">
            <summary>PIN-Speicher und optionale Lesereinstellungen</summary>
            <p>
              Die Kasse speichert die geprüfte PIN in der Windows-Anmeldeinformationsverwaltung
              oder im Linux-Schlüsselbund (Secret Service). Sicherungen enthalten keine PIN.
            </p>
            <p>
              Umgebungsvariablen sind optional. <code>RKSV_READER</code> wählt den Leser aus.
              <code>RKSV_CARD_PIN</code> dient nur als Ersatz, wenn keine gespeicherte PIN verfügbar ist.
            </p>
          </details>

          <p v-if="selected.id === 'fiscal' && demo" class="sg-note">
            Auf der Demokasse wird nur geübt. Die echte Inbetriebnahme erfolgt auf dem Gerät, das am Stand kassiert.
          </p>
          <p v-else-if="selected.id === 'fiscal'" class="sg-note">
            Erst nach erfolgreicher Prüfung des Startbelegs gibt die Kasse den Echtbetrieb frei.
          </p>

          <div v-if="status(selected.id) !== 'skip'" class="sg-card-foot">
            <span class="sg-where">Kassenmenü · {{ selected.where }}</span>
            <button
              type="button"
              class="sg-go"
              :class="{ 'sg-go--secondary': status(selected.id) === 'done' }"
              @click="go(selected.id)"
            >
              {{ status(selected.id) === 'done' ? 'Erneut öffnen' : selected.action }}
              <ArrowRight :size="20" aria-hidden="true" />
            </button>
          </div>
        </article>

        <p class="sg-banner sg-banner--lock" role="note">
          <Lock :size="20" aria-hidden="true" />
          <span v-if="allDone">
            <strong>Checkliste erledigt.</strong> Sie dient nur zur Orientierung und schaltet keinen Echtbetrieb frei.
            Ob die Kasse produktiv signiert, zeigt allein der RKSV-Bereich.
          </span>
          <span v-else>
            Diese Checkliste schaltet keinen Echtbetrieb frei. Echte Belege gibt es erst nach abgeschlossener
            RKSV-Inbetriebnahme mit geprüftem Startbeleg.
          </span>
        </p>
      </div>
    </div>
  </section>
</template>

<style scoped>
.setup-guide {
  --ink: #122840;
  --muted: #53687f;
  --line: #dde4ed;
  --primary: #175cd3;
  box-sizing: border-box;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr);
  height: 100%;
  min-height: 0;
  max-height: 100dvh;
  background: #f3f6fa;
  color: var(--ink);
  font: 1rem/1.45 'DM Sans Variable', system-ui, sans-serif;
}
.setup-guide *, .setup-guide *::before, .setup-guide *::after { box-sizing: border-box; }
button { font: inherit; cursor: pointer; }
button:focus-visible { outline: 3px solid var(--primary, #175cd3); outline-offset: 2px; }

.sg-head {
  display: flex;
  align-items: center;
  gap: 16px;
  padding: 12px 20px;
  background: white;
  border-bottom: 1px solid var(--line);
}
.sg-title { min-width: 0; }
h1 { margin: 0; font-size: 1.4rem; line-height: 1.2; }
.sg-progress-text { margin: 2px 0 0; color: var(--muted); font-size: .95rem; }
.sg-progress {
  flex: 1;
  height: 10px;
  min-width: 80px;
  border-radius: 999px;
  background: #e5ebf2;
  overflow: hidden;
}
.sg-progress span { display: block; height: 100%; background: #1f8a4c; border-radius: inherit; transition: width .3s; }
.sg-later {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 52px;
  padding: 0 18px;
  border: 1px solid #b7c4d3;
  border-radius: 12px;
  background: white;
  color: var(--ink);
  font-weight: 700;
  white-space: nowrap;
}

.sg-body {
  display: grid;
  grid-template-columns: minmax(240px, 300px) minmax(0, 1fr);
  gap: 16px;
  min-height: 0;
  padding: 16px 20px;
  overflow: auto;
}
.sg-steps { display: flex; flex-direction: column; gap: 12px; min-height: 0; }
ol { list-style: none; margin: 0; padding: 0; display: flex; flex-direction: column; gap: 8px; }
.sg-step {
  display: flex;
  align-items: center;
  gap: 12px;
  width: 100%;
  min-height: 60px;
  padding: 8px 12px;
  border: 2px solid transparent;
  border-radius: 14px;
  background: white;
  color: var(--ink);
  text-align: left;
  box-shadow: 0 1px 2px #1228400f;
}
.sg-step--selected { border-color: var(--primary); background: #eef4ff; }
.sg-step-mark { flex: 0 0 32px; display: grid; place-items: center; }
.sg-step-no {
  display: grid;
  place-items: center;
  width: 30px;
  height: 30px;
  border-radius: 50%;
  border: 2px solid #8599ad;
  font-weight: 750;
  color: var(--muted);
}
.sg-step--next .sg-step-no { border-color: var(--primary); background: var(--primary); color: white; }
.sg-step--done .sg-step-mark { color: #1f8a4c; }
.sg-step-text { display: flex; flex-direction: column; min-width: 0; }
.sg-step-text strong { font-size: 1rem; line-height: 1.25; }
.sg-step-text small { font-size: .85rem; color: var(--muted); }
.sg-step--done .sg-step-text small { color: #17603a; font-weight: 700; }
.sg-step--next .sg-step-text small { color: #1849a9; font-weight: 700; }

.sg-restore {
  display: flex;
  align-items: center;
  gap: 12px;
  min-height: 60px;
  padding: 8px 12px;
  border: 1px dashed #8599ad;
  border-radius: 14px;
  background: transparent;
  color: var(--ink);
  text-align: left;
}
.sg-restore span { display: flex; flex-direction: column; }
.sg-restore small { color: var(--muted); font-size: .85rem; }

.sg-main { display: flex; flex-direction: column; gap: 12px; min-width: 0; }
.sg-intro { margin: 0; padding: 12px 16px; background: white; border-radius: 14px; border: 1px solid var(--line); }
.sg-banner { display: flex; align-items: flex-start; gap: 10px; margin: 0; padding: 12px 14px; border-radius: 12px; }
.sg-banner svg { flex: 0 0 auto; margin-top: 2px; }
.sg-banner--demo { background: #fff1d6; color: #6b3900; }
.sg-banner--lock { background: #e8eef6; color: #233c57; }
.sg-banner--live { background: #fdecea; color: #7c1f20; }

.sg-card {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 18px 20px;
  background: white;
  border-radius: 18px;
  box-shadow: 0 8px 32px #12284014;
}
.sg-card-head { display: flex; align-items: flex-start; gap: 14px; }
.sg-card-head > div { flex: 1; min-width: 0; }
.sg-card-icon {
  display: grid;
  place-items: center;
  flex: 0 0 52px;
  height: 52px;
  border-radius: 14px;
  background: #eef4ff;
  color: var(--primary);
}
h2 { margin: 0; font-size: 1.3rem; line-height: 1.25; }
.sg-card-head p { margin: 2px 0 0; color: var(--muted); }
.sg-badge {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 6px 12px;
  border-radius: 999px;
  font-size: .9rem;
  font-weight: 750;
  white-space: nowrap;
}
.sg-badge--done { background: #e3f6ea; color: #17603a; }
.sg-badge--next { background: #e0eaff; color: #1849a9; }
.sg-badge--open { background: #eef2f6; color: #465e78; }
.sg-badge--skip { background: #fff4ed; color: #7a2709; }
.sg-tasks { margin: 0; padding-left: 22px; display: flex; flex-direction: column; gap: 6px; }
.sg-tasks li::marker { color: var(--primary); }
.sg-pin-info summary { padding: 12px 0; color: var(--primary); font-weight: 700; cursor: pointer; }
.sg-pin-info p { margin: 0 0 8px; }
.sg-note { margin: 0; padding: 10px 12px; border-left: 4px solid #f5a524; background: #fffaf0; color: #5c3200; border-radius: 6px; }
.sg-note--live { display: flex; flex-direction: column; gap: 6px; border-left-color: #c4320a; background: #fff4ed; color: #7a2709; }
.sg-note--live p { margin: 0; }
.sg-step--skip .sg-step-text small { color: #7a2709; font-weight: 700; }
.sg-step--skip .sg-step-no { border-style: dashed; }
.sg-card-foot { display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; }
.sg-where { color: var(--muted); font-size: .95rem; }
.sg-go {
  display: inline-flex;
  align-items: center;
  gap: 10px;
  min-height: 56px;
  padding: 0 22px;
  border: 0;
  border-radius: 12px;
  background: var(--primary);
  color: white;
  font-weight: 750;
  font-size: 1.05rem;
}
.sg-go--secondary { background: white; color: var(--primary); border: 2px solid var(--primary); }

@media (max-width: 980px) {
  .sg-head { padding: 10px 14px; gap: 12px; }
  .sg-body { grid-template-columns: 240px minmax(0, 1fr); gap: 12px; padding: 12px 14px; }
  .sg-card { padding: 14px 16px; }
}
@media (max-height: 700px) {
  .sg-intro { font-size: .95rem; padding: 10px 14px; }
  .sg-step, .sg-restore { min-height: 56px; padding: 6px 10px; }
}
@media (prefers-reduced-motion: reduce) {
  .sg-progress span { transition: none; }
}
</style>
