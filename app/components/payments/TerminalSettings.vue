<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { CreditCard, X } from '@lucide/vue'
import type { TerminalApi } from './desktop'
import { isZvt, providerLabels, type Provider, type TerminalConfig } from './types'

const props = defineProps<{ api: TerminalApi }>()
const emit = defineEmits<{ close: [] }>()
const dialog = ref<HTMLElement>()
const saved = ref<TerminalConfig>()
const draft = ref<TerminalConfig>({ provider: 'manual', merchant: '', terminal: '', test: false })
const local = computed(() => isZvt(draft.value.provider))
const manual = computed(() => draft.value.provider === 'manual')
const incomplete = computed(() => (local.value && !trusted.value) || !manual.value && (!draft.value.merchant || !draft.value.terminal))
const code = ref('')
const location = ref('')
const trusted = ref(false)
const busy = ref(false)
const error = ref('')
const notice = ref('')

function choose(provider: Provider) {
  if (busy.value || draft.value.provider === provider) return
  trusted.value = false
  code.value = location.value = ''
  draft.value = saved.value?.provider === provider
    ? { ...saved.value } : { provider, merchant: '', terminal: '', test: false }
  notice.value = error.value = ''
}

async function run(action: 'load' | 'pair' | 'test' | 'save') {
  if (busy.value) return
  busy.value = true
  notice.value = error.value = ''
  try {
    const config = { ...draft.value }
    if (action === 'load') {
      saved.value = await props.api.config()
      draft.value = { ...saved.value }
    } else if (action === 'pair') {
      draft.value.terminal = await props.api.pair(config, code.value, location.value)
      notice.value = 'Lesegerät gekoppelt. Zum Aktivieren speichern.'
    } else if (action === 'test') {
      notice.value = await props.api.test(config) || 'Verbindung erfolgreich geprüft.'
    } else {
      await props.api.configure(config)
      saved.value = config
      notice.value = 'Einstellung gespeichert.'
    }
  } catch (problem) {
    error.value = typeof problem === 'string' ? problem : 'Einstellungen konnten nicht geprüft werden.'
  } finally {
    if (action === 'pair') code.value = ''
    busy.value = false
  }
}

onMounted(() => {
  dialog.value?.focus()
  void run('load')
})
</script>

<template>
  <div class="shade">
    <section ref="dialog" role="dialog" aria-modal="true" aria-labelledby="terminal-title" tabindex="-1" @keydown.esc="!busy && emit('close')">
      <header>
        <h2 id="terminal-title"><CreditCard /> Kartenterminal</h2>
        <button class="ui-button ui-secondary" aria-label="Schließen" :disabled="busy" @click="emit('close')"><X /></button>
      </header>
      <div class="body">
        <template v-if="saved">
          <p>Aktiv · <strong>{{ providerLabels[saved.provider] }}</strong> {{ saved.terminal }}</p>
          <div class="choices" role="group" aria-label="Anbieter">
            <button class="ui-button ui-secondary ui-choice" v-for="(label, provider) in providerLabels" :key="provider" :aria-pressed="draft.provider === provider"
              :disabled="busy" @click="choose(provider)">{{ label }}</button>
          </div>
          <p v-if="manual">Betrag selbst am externen Terminal eingeben. Zahlung und Erstattung nach Erfolg in der Kasse bestätigen.</p>
          <div v-else class="fields" @input="notice = error = ''">
            <p class="hint">Automatische Kartenzahlungen sind nur im RKSV-Produktivbetrieb möglich. Bei geteilter Zahlung zuerst die Karte belasten, danach Bargeld annehmen.</p>
            <label>{{ local ? 'Terminal-ID' : 'Händlerkennung' }}
              <input class="ui-field" v-model.trim="draft.merchant" :disabled="busy" autocomplete="off" spellcheck="false"
                :placeholder="local ? '8 Ziffern' : draft.provider === 'stripe' ? 'acct_…' : 'SumUp-Händlercode'">
            </label>
            <label>{{ local ? 'ZVT-Adresse und Port' : 'Lesegerät-ID' }}
              <input class="ui-field" v-model.trim="draft.terminal" :disabled="busy" autocomplete="off" spellcheck="false"
                :placeholder="local ? '192.168.1.20:20007' : draft.provider === 'stripe' ? 'tmr_…' : 'rdr_…'">
            </label>
            <p class="hint">{{ local ? 'Sechsstelliges ZVT-Passwort' : 'Gateway-Token dieser Kasse' }} unter Windows als generische Anmeldeinformation hinterlegen, unter Linux im Schlüsselbund mit dem Attribut „imbuss-payment“.
              <strong>Imbuss/{{ draft.provider }}/{{ draft.merchant || (local ? 'Terminal-ID' : 'Händlerkennung') }}</strong>
            </p>
            <details v-if="!local && !draft.test">
              <summary>Neues Lesegerät koppeln</summary>
              <label v-if="draft.provider === 'stripe'">Standort-ID
                <input class="ui-field" v-model.trim="location" :disabled="busy" placeholder="tml_…" autocomplete="off">
              </label>
              <label>Kopplungscode vom Lesegerät
                <input class="ui-field" v-model.trim="code" :disabled="busy" autocomplete="off" spellcheck="false">
              </label>
              <button class="ui-button ui-secondary" :disabled="busy || !draft.merchant || !code || (draft.provider === 'stripe' && !location)" @click="run('pair')">Lesegerät koppeln</button>
            </details>
            <template v-if="local">
              <p id="zvt-warning" class="ui-warning" role="alert">Port 20007 überträgt auch das Passwort unverschlüsselt.</p>
              <label class="check"><input class="ui-check" v-model="trusted" aria-describedby="zvt-warning" type="checkbox" :disabled="busy"> Der Anbieter hat ZVT mit Belegdruck freigeschaltet. Das Terminal ist im isolierten Kassennetz.</label>
            </template>
            <label v-else class="check"><input class="ui-check" v-model="draft.test" type="checkbox" :disabled="busy"> Nur Testumgebung prüfen · Keine Aktivierung</label>
          </div>
        </template>
        <p v-if="error" class="error" role="alert">{{ error }}</p>
        <p v-if="busy || notice" class="hint" role="status">{{ busy ? 'Bitte warten …' : notice }}</p>
      </div>
      <footer>
        <button class="ui-button ui-secondary" v-if="!saved" :disabled="busy" @click="run('load')">Erneut laden</button>
        <template v-else>
          <button class="ui-button ui-secondary" v-if="!manual" :disabled="busy || incomplete" @click="run('test')">Verbindung testen</button>
          <button class="ui-button ui-primary primary" :disabled="busy || incomplete || draft.test" @click="run('save')">Speichern</button>
        </template>
      </footer>
    </section>
  </div>
</template>

<style scoped>
.shade { position: fixed; inset: 0; z-index: 51; display: grid; place-items: center; padding: 14px; background: #12284087; }
section { width: min(720px,100%); background: white; border-radius: 20px; box-shadow: 0 16px 70px #12284044; overflow: hidden; max-height: calc(100dvh - 28px); display: flex; flex-direction: column; outline: none; }
header, footer, h2, .check, .choices { display: flex; align-items: center; gap: 8px; }
header, footer { padding: 12px 20px; justify-content: space-between; border-bottom: 1px solid var(--line); }
footer { border-top: 1px solid var(--line); justify-content: flex-end; flex-wrap: wrap; }
.body { display: grid; gap: 16px; padding: 20px; overflow: auto; overflow-wrap: anywhere; }
.fields { display: grid; grid-template-columns: repeat(auto-fit,minmax(min(240px,100%),1fr)); gap: 14px; }
details { grid-column: 1 / -1; }
summary { line-height: 48px; color: #164eb2; font-weight: 700; cursor: pointer; }
details label { display: block; }
details label + label, details button { margin-top: 12px; }
.hint, .check, .ui-warning { grid-column: 1 / -1; }
.hint, .error { padding: 12px; border-radius: 10px; background: #eef5ff; color: #27496f; }
.hint strong { display: block; user-select: text; }
.error { background: #ffebeb; color: #942627; }
.choices { flex-wrap: wrap; }
.choices button { flex: auto; padding-inline: 10px; }
header button { width: 46px; min-height: 46px; padding: 0; }
.ui-field { display: block; margin-top: 6px; }
.check { align-items: flex-start; }
@media (max-height: 700px) {
  .body { padding-block: 10px; gap: 10px; }
  .fields { row-gap: 10px; }
  .hint { padding-block: 8px; }
}
</style>
