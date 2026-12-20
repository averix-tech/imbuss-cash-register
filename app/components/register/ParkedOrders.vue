<script setup lang="ts">
import { Clock3, RotateCcw, Save, Trash2, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import {
  calculateOrderSummary,
  formatEuro,
  MAX_ORDER_NAME_LENGTH,
  type OrderDraft,
  type ParkedOrder,
} from '../../domain/register'
import { trimVisibleText } from '../../domain/visibleText'

const props = defineProps<{
  draft: OrderDraft
  currentName?: string
  currentId?: string
  modified?: boolean
  /** Grund, warum die offene Bestellung derzeit nicht gespeichert werden darf. */
  blockedReason?: string
  orders: readonly ParkedOrder[]
  disabled?: boolean
  busy?: boolean
  error?: string
}>()

const emit = defineEmits<{
  park: [name: string]
  resume: [order: ParkedOrder]
  discard: [id: string]
  close: []
}>()

const dialog = ref<HTMLElement>()
const nameInput = ref(props.currentName ?? '')
const nameError = ref('')
const pendingResume = ref<ParkedOrder | null>(null)
const pendingDiscard = ref<ParkedOrder | null>(null)
const discardSubmitted = ref(false)

const locked = computed(() => props.disabled === true || props.busy === true)
const hasUnsavedChanges = computed(() => props.modified && pendingDiscard.value?.id === props.currentId)
const discardLocked = computed(() => locked.value || discardSubmitted.value || hasUnsavedChanges.value)
const hasOpenOrder = computed(() => props.draft.lines.length > 0)
const currentItemCount = computed(() => props.draft.lines.reduce((sum, line) => sum + line.quantity, 0))

function parkedLinesText(order: ParkedOrder): string {
  return order.lines
    .map(line => {
      const extras = line.extras.length > 0
        ? ` (${line.extras.map(extra => extra.name).join(', ')})`
        : ''
      const note = line.note.trim() !== '' ? ` – Notiz: ${line.note.trim()}` : ''
      return `${line.quantity}× ${line.name}${extras}${note}`
    })
    .join(' · ')
}

function parkCurrent(): void {
  if (locked.value) return
  if (!hasOpenOrder.value) {
    nameError.value = 'Es gibt keine offene Bestellung zum Parken.'
    return
  }
  if (props.blockedReason) return
  const name = trimVisibleText(nameInput.value)
  if (name === null) {
    nameError.value = 'Bitte geben Sie einen sichtbaren Namen für die Bestellung ein.'
    return
  }
  if (name.length > MAX_ORDER_NAME_LENGTH) {
    nameError.value = `Name darf höchstens ${MAX_ORDER_NAME_LENGTH} Zeichen lang sein.`
    return
  }
  nameError.value = ''
  emit('park', name)
}

function requestResume(order: ParkedOrder): void {
  if (locked.value) return
  // Auch ohne Positionen können Notiz und Rabatt noch ungespeichert sein.
  if (hasOpenOrder.value || (props.currentId && props.modified)) {
    pendingResume.value = order
    return
  }
  emit('resume', order)
}

function cancelConflict(): void {
  if (props.busy) return
  pendingResume.value = null
}

function confirmDiscardAndResume(): void {
  if (locked.value || !pendingResume.value) return
  const order = pendingResume.value
  pendingResume.value = null
  emit('resume', order)
}

function requestDiscard(order: ParkedOrder): void {
  if (locked.value) return
  pendingDiscard.value = order
  discardSubmitted.value = false
}

function cancelDiscard(): void {
  if (props.busy) return
  pendingDiscard.value = null
  discardSubmitted.value = false
}

function confirmDiscard(): void {
  if (discardLocked.value || !pendingDiscard.value) return
  const order = pendingDiscard.value
  discardSubmitted.value = true
  emit('discard', order.id)
}

function close(): void {
  if (props.busy || discardSubmitted.value) return
  emit('close')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.stopPropagation()
  if (pendingDiscard.value) {
    cancelDiscard()
  } else if (pendingResume.value) {
    cancelConflict()
  } else {
    close()
  }
}

watch(() => props.busy, (busy, wasBusy) => {
  if (busy) {
    discardSubmitted.value = true
  } else if (wasBusy) {
    discardSubmitted.value = false
  }
})

watch(() => props.error, (error) => {
  if (error) discardSubmitted.value = false
})

watch(() => props.orders, (orders) => {
  if (pendingDiscard.value && !orders.some(order => order.id === pendingDiscard.value?.id)) {
    pendingDiscard.value = null
    discardSubmitted.value = false
  }
  if (pendingResume.value && !orders.some(order => order.id === pendingResume.value?.id)) {
    pendingResume.value = null
  }
})

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
})
</script>

<template>
  <div class="dialog-backdrop">
    <section
      ref="dialog"
      class="dialog-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="parked-orders-title"
      :inert="!!pendingDiscard"
      tabindex="-1"
    >
      <header class="dialog-head">
        <div>
          <p class="eyebrow">Bestellungen</p>
          <h2 id="parked-orders-title">Geparkte Bestellungen</h2>
        </div>
        <button
          type="button"
          class="icon-button"
          :disabled="busy"
          aria-label="Dialog schließen"
          @click="close"
        >
          <X :size="22" />
        </button>
      </header>

      <div class="dialog-body">
        <section v-if="pendingResume" class="conflict" role="alertdialog" aria-labelledby="parked-conflict-title" aria-describedby="parked-conflict-hint">
          <h3 id="parked-conflict-title">Offene Bestellung wird ersetzt</h3>
          <p id="parked-conflict-hint">
            <template v-if="currentId && !modified">
              Wenn Sie „{{ pendingResume.name }}“ wiederaufnehmen, wird „{{ currentName }}“ geschlossen.
              Sie bleibt unverändert gespeichert.
            </template>
            <template v-else-if="!hasOpenOrder || blockedReason">
              Wenn Sie „{{ pendingResume.name }}“ wiederaufnehmen, gehen ungespeicherte Änderungen
              an „{{ currentName }}“ einschließlich Notiz und Rabatt verloren.
              Wählen Sie „Abbrechen“, um die Änderungen zu behalten.
              <template v-if="!hasOpenOrder">Fügen Sie vor dem Speichern Ersatzartikel hinzu.</template>
              <template v-else>Fügen Sie vor dem Speichern Artikel hinzu oder verringern Sie den Rabatt.</template>
            </template>
            <template v-else>
              Wenn Sie „{{ pendingResume.name }}“ wiederaufnehmen, wird Ihre aktuelle Bestellung
              mit {{ currentItemCount }} Artikeln verworfen. Änderungen sind nicht gespeichert.
              Parken Sie sie zuerst, wenn Sie sie behalten möchten.
            </template>
          </p>
          <div class="conflict-actions">
            <button
              type="button"
              class="secondary-button"
              :disabled="busy"
              @click="cancelConflict"
            >
              Abbrechen
            </button>
            <button
              type="button"
              class="danger-button"
              :disabled="locked"
              @click="confirmDiscardAndResume"
            >
              Aktuelle verwerfen und wiederaufnehmen
            </button>
          </div>
        </section>

        <template v-else>
          <form class="park-form" @submit.prevent="parkCurrent">
            <label for="parked-order-name">Name der Bestellung</label>
            <div class="park-row">
              <input
                id="parked-order-name"
                v-model="nameInput"
                type="text"
                :maxlength="MAX_ORDER_NAME_LENGTH"
                :disabled="locked"
                placeholder="z. B. Tisch 3, Abholung Müller"
                autocomplete="off"
              >
              <button
                type="submit"
                class="primary-button"
                :disabled="locked || !hasOpenOrder || !!blockedReason"
              >
                <Save :size="18" aria-hidden="true" />
                {{ currentName ? 'Aktualisieren' : 'Bestellung parken' }}
              </button>
            </div>
            <p v-if="!hasOpenOrder" class="hint">
              Keine offene Bestellung zum Parken. Nehmen Sie zuerst Artikel auf.
            </p>
            <p v-else-if="blockedReason" class="notice notice--warning park-blocked" role="status">{{ blockedReason }}</p>
            <p v-if="nameError" class="notice notice--error" role="alert">{{ nameError }}</p>
          </form>

          <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>

          <section class="parked-list-section" aria-labelledby="parked-list-title">
            <h3 id="parked-list-title">Gespeicherte Bestellungen ({{ orders.length }})</h3>
            <p v-if="orders.length === 0" class="empty-list">
              Noch keine Bestellungen geparkt.
            </p>
            <ul v-else class="parked-list">
              <li v-for="order in orders" :key="order.id" class="parked-order" :data-parked-id="order.id">
                <div class="parked-info">
                  <strong>{{ order.name }}</strong>
                  <p class="parked-meta">
                    <Clock3 :size="15" aria-hidden="true" />
                    {{ calculateOrderSummary(order).itemCount }} Artikel · {{ formatEuro(calculateOrderSummary(order).totalCents) }}
                  </p>
                  <p class="parked-lines">{{ parkedLinesText(order) }}</p>
                  <p v-if="order.note.trim()" class="parked-note">Notiz: {{ order.note }}</p>
                </div>
                <div class="parked-actions">
                  <button
                    type="button"
                    class="resume-button"
                    :disabled="locked"
                    :aria-label="`Bestellung ${order.name} wiederaufnehmen`"
                    @click="requestResume(order)"
                  >
                    <RotateCcw :size="18" aria-hidden="true" />
                    Wiederaufnehmen
                  </button>
                  <button
                    type="button"
                    class="discard-button"
                    :disabled="locked"
                    :aria-label="`Bestellung ${order.name} löschen`"
                    @click="requestDiscard(order)"
                  >
                    <Trash2 :size="18" aria-hidden="true" />
                    Löschen
                  </button>
                </div>
              </li>
            </ul>
          </section>
        </template>
      </div>

      <footer v-if="!pendingResume && !pendingDiscard" class="dialog-actions">
        <button type="button" class="secondary-button" :disabled="busy" @click="close">
          Schließen
        </button>
      </footer>
    </section>

    <div v-if="pendingDiscard" class="discard-backdrop">
      <section
        class="discard-card"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="parked-discard-title"
        aria-describedby="parked-discard-hint"
        tabindex="-1"
      >
        <div class="discard-head">
          <Trash2 :size="22" aria-hidden="true" />
          <h3 id="parked-discard-title">Unbezahlte Parkbestellung löschen?</h3>
        </div>
        <p v-if="hasUnsavedChanges" id="parked-discard-hint" class="discard-hint">
          Die geöffnete Bestellung enthält ungespeicherte Änderungen. Bitte zuerst aktualisieren oder kassieren.
        </p>
        <p v-else id="parked-discard-hint" class="discard-hint">
          Die Bestellung „{{ pendingDiscard.name }}“ über
          {{ formatEuro(calculateOrderSummary(pendingDiscard).totalCents) }} wird endgültig gelöscht.
          Das kann nicht rückgängig gemacht werden.
        </p>
        <dl class="discard-facts">
          <div>
            <dt>Name</dt>
            <dd>{{ pendingDiscard.name }}</dd>
          </div>
          <div>
            <dt>Betrag</dt>
            <dd>{{ formatEuro(calculateOrderSummary(pendingDiscard).totalCents) }}</dd>
          </div>
        </dl>
        <p v-if="error" class="notice notice--error" role="alert">{{ error }}</p>
        <div class="discard-actions">
          <button
            type="button"
            class="secondary-button cancel-discard"
            :disabled="busy"
            @click="cancelDiscard"
          >
            Abbrechen
          </button>
          <button
            type="button"
            class="danger-button confirm-discard-button"
            :disabled="discardLocked"
            @click="confirmDiscard"
          >
            {{ busy ? 'Wird gelöscht …' : 'Endgültig löschen' }}
          </button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.dialog-backdrop {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: grid;
  place-items: center;
  padding: 16px;
  background: rgb(18 40 64 / .48);
}
.dialog-card {
  width: min(760px, 100%);
  max-height: calc(100dvh - 32px);
  overflow: hidden;
  display: flex;
  flex-direction: column;
  border-radius: 18px;
  background: white;
  color: var(--ink, #122840);
  box-shadow: 0 20px 60px rgb(18 40 64 / .28);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
  outline: none;
}
.dialog-card * { box-sizing: border-box; }
.dialog-card :is(h2, h3, p, ul) { margin: 0; }
.dialog-head {
  flex: 0 0 auto;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 20px 22px 14px;
  border-bottom: 1px solid var(--line, #dde4ed);
}
.eyebrow {
  margin-bottom: 3px !important;
  color: var(--muted, #53687f);
  font-size: .82rem;
  font-weight: 750;
  letter-spacing: .04em;
  text-transform: uppercase;
}
h2 { font-size: 1.35rem; letter-spacing: -.03em; }
.dialog-body {
  flex: 1 1 auto;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 18px 22px;
  display: flex;
  flex-direction: column;
  gap: 18px;
}
button,
input {
  font: inherit;
  color: inherit;
}
button {
  cursor: pointer;
  touch-action: manipulation;
}
button:disabled { cursor: default; opacity: .55; }
button:focus-visible,
input:focus-visible {
  outline: 3px solid var(--primary, #175cd3);
  outline-offset: 2px;
}
button.icon-button {
  display: grid;
  place-items: center;
  min-width: 48px;
  min-height: 48px;
  border: 1px solid #d5e0ed;
  border-radius: 12px;
  background: #f5f8fc;
}
.park-form { display: flex; flex-direction: column; gap: 8px; }
.park-form label { font-size: .95rem; font-weight: 700; }
.park-row { display: flex; gap: 8px; align-items: stretch; }
.park-row input {
  flex: 1;
  min-width: 0;
  min-height: 50px;
  padding: 10px 12px;
  border: 1px solid #cfdbea;
  border-radius: 12px;
  background: #fbfcfe;
  user-select: text;
  -webkit-user-select: text;
}
.primary-button,
.secondary-button,
.danger-button,
.resume-button,
.discard-button {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 7px;
  min-height: 50px;
  padding: 0 15px;
  border-radius: 12px;
  font-weight: 750;
}
.primary-button { border: none; background: var(--primary, #175cd3); color: white; white-space: nowrap; }
.secondary-button { border: 1px solid #cfdbea; background: white; }
.danger-button { border: none; background: #b42318; color: white; }
.resume-button { border: 1px solid #b9d5fa; background: #edf4ff; color: #164eb2; white-space: nowrap; }
.discard-button { border: 1px solid #f0b8b4; background: white; color: #a1251d; white-space: nowrap; }
.parked-actions {
  display: flex;
  align-items: center;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 6px;
}
.hint { color: var(--muted, #53687f); font-size: .88rem; }
.notice { padding: 10px 12px; border-radius: 10px; font-size: .92rem; font-weight: 600; }
.notice--error { background: #ffebeb; color: #942627; }
.notice--warning { background: #fff1d6; color: #7a4100; }
.parked-list-section { display: flex; flex-direction: column; gap: 8px; }
.parked-list-section h3 { font-size: 1rem; }
.empty-list {
  padding: 18px;
  border-radius: 12px;
  background: #f3f7fc;
  color: var(--muted, #53687f);
  text-align: center;
}
.parked-list {
  list-style: none;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.parked-order {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 12px;
  border: 1px solid var(--line, #dde4ed);
  border-radius: 14px;
  background: #fbfcfe;
}
.parked-info { min-width: 0; display: flex; flex-direction: column; gap: 4px; }
.parked-info strong { font-size: 1.05rem; overflow-wrap: anywhere; }
.parked-meta {
  display: flex;
  align-items: center;
  gap: 5px;
  color: var(--muted, #53687f);
  font-size: .9rem;
  font-weight: 650;
}
.parked-lines {
  color: var(--muted, #53687f);
  font-size: .84rem;
  line-height: 1.35;
  overflow-wrap: anywhere;
}
.parked-note {
  padding: 4px 8px;
  border-radius: 7px;
  background: #fff7e3;
  color: #6b4700;
  font-size: .84rem;
  font-weight: 600;
  overflow-wrap: anywhere;
}
.conflict {
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 16px;
  border: 1px solid #f2b8b5;
  border-radius: 14px;
  background: #fff5f4;
}
.conflict h3 { font-size: 1.08rem; color: #8f1d16; }
.conflict p { line-height: 1.45; color: #5d2a26; }
.conflict-actions {
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 4px;
}
.dialog-actions {
  flex: 0 0 auto;
  display: flex;
  justify-content: flex-end;
  padding: 14px 22px 20px;
  border-top: 1px solid var(--line, #dde4ed);
  background: white;
}
.discard-backdrop {
  position: fixed;
  inset: 0;
  z-index: 60;
  display: grid;
  place-items: center;
  padding: 16px;
  background: rgb(18 40 64 / .55);
}
.discard-card {
  width: min(500px, 100%);
  max-height: calc(100dvh - 32px);
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 10px;
  padding: 20px;
  border-radius: 18px;
  background: white;
  color: var(--ink, #122840);
  box-shadow: 0 20px 60px rgb(18 40 64 / .32);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
}
.discard-card * { box-sizing: border-box; }
.discard-card :is(h3, p, dl, dd) { margin: 0; }
.discard-head { display: flex; align-items: center; gap: 8px; color: #9c1c14; }
.discard-head h3 { font-size: 1.12rem; color: var(--ink, #122840); }
.discard-hint { color: var(--muted, #53687f); font-size: .92rem; line-height: 1.45; }
.discard-facts {
  display: flex;
  flex-direction: column;
  gap: 5px;
  padding: 10px 12px;
  border-radius: 11px;
  background: #f3f7fc;
}
.discard-facts div { display: flex; justify-content: space-between; gap: 12px; }
.discard-facts dt { color: var(--muted, #53687f); font-size: .88rem; }
.discard-facts dd { font-weight: 750; text-align: right; overflow-wrap: anywhere; }
.discard-actions {
  display: flex;
  justify-content: flex-end;
  flex-wrap: wrap;
  gap: 8px;
  margin-top: 4px;
}
@media (max-width: 600px) {
  .dialog-head, .dialog-body, .dialog-actions { padding-inline: 16px; }
  .park-row, .parked-order { flex-direction: column; align-items: stretch; }
  .parked-actions { flex-direction: column; align-items: stretch; }
  .resume-button, .discard-button { width: 100%; }
  .discard-actions { flex-direction: column-reverse; }
}
</style>
