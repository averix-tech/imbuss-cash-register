<script setup lang="ts">
import { CheckCircle2, LockKeyhole, PlayCircle, TriangleAlert, Wallet } from '@lucide/vue'
import { computed, ref, watch } from 'vue'
import { formatEuro } from '../../domain/register'
import { centsToEuroInput, parseEuroToCents } from '../register/euro'
import {
  DIFFERENCE_LABELS,
  differenceKind,
  expectedFromTotals,
  formatSignedEuro,
  formatViennaDateTime,
  MOVEMENT_LABELS,
  movementSignedCents,
  ref as reference,
} from './operations'
import OperatorSwitch from '../staff/OperatorSwitch.vue'
import { useStaff } from '../staff/staff'
import CashCount from './CashCount.vue'
import type { CashCounts } from './types'
import ShiftTable from './ShiftTable.vue'
import type { Operations } from './useOperations'

const props = defineProps<{ ops: Operations }>()
const emit = defineEmits<{ movement: [] }>()

const { shift, shiftLoaded, lastClosed, history, historyLoaded, busy } = props.ops

const OPENING_PRESETS = [10000, 15000, 20000]

const staff = useStaff()
const openingText = ref('')
const openingCounts = ref<CashCounts>()
const closingCounts = ref<CashCounts>()
const countedText = ref('')
const confirmClose = ref(false)
const closing = ref(false)
const foreignText = ref<Record<string, string>>({})
const foreignCounts = computed(() => {
  const codes = Object.keys(shift.value?.foreign ?? {})
  if (!codes.length) return undefined
  const counts: Record<string, number> = {}
  for (const code of codes) {
    const units = parseEuroToCents(foreignText.value[code] ?? '')
    if (units === null) return null
    counts[code] = units
  }
  return counts
})

const openingCents = computed(() => {
  const cents = parseEuroToCents(openingText.value)
  return cents !== null && cents <= 10_000_000 ? cents : null
})
const openingInvalid = computed(() => openingText.value.trim() !== '' && openingCents.value === null)
const countedCents = computed(() => parseEuroToCents(countedText.value))
const countedInvalid = computed(() => countedText.value.trim() !== '' && countedCents.value === null)
const expectedCents = computed(() => shift.value?.totals.expectedCents ?? 0)
const differenceCents = computed(() =>
  countedCents.value === null ? null : countedCents.value - expectedCents.value,
)
const totalsInconsistent = computed(() =>
  !!shift.value && expectedFromTotals(shift.value.totals) !== shift.value.totals.expectedCents,
)

// Eine neue Eingabe verlangt eine neue Bestätigung.
watch([countedText, expectedCents, foreignCounts], () => { confirmClose.value = false })
watch(() => shift.value?.shiftId, () => {
  foreignText.value = {}
  openingCounts.value = closingCounts.value = undefined
  confirmClose.value = false
  countedText.value = ''
  closing.value = false
})

async function open(): Promise<void> {
  if (staff?.required.value || busy.value || openingCents.value === null) return
  if (await props.ops.openShift(openingCents.value, openingCounts.value)) openingText.value = ''
}

function startClose(): void {
  if (busy.value) return
  closing.value = true
  confirmClose.value = false
}

function cancelClose(): void {
  if (busy.value) return
  closing.value = false
  confirmClose.value = false
}

async function close(): Promise<void> {
  if (foreignCounts.value === null || staff?.required.value || busy.value || countedCents.value === null || !confirmClose.value) return
  if (await props.ops.closeShift(countedCents.value, closingCounts.value, foreignCounts.value)) {
    countedText.value = ''
    confirmClose.value = false
    closing.value = false
  }
}
</script>

<template>
  <div class="panel">
    <OperatorSwitch v-if="staff?.required.value" :disabled="busy" />
    <p v-if="staff?.operator.value && staff.clock.value && !shift && !staff.clock.value.present" class="muted">
      Noch nicht eingestempelt. Unter dem Bedienernamen „Kommen“ wählen.
    </p>
    <p v-if="staff?.operator.value && staff.clock.value?.present && (closing || lastClosed)" class="muted">
      Noch eingestempelt. Bei Dienstende unter dem Bedienernamen „Gehen“ wählen.
    </p>
    <p v-if="!shiftLoaded" class="muted">Schicht wird geladen …</p>

    <!-- Keine offene Schicht: Eröffnung -->
    <section v-else-if="!shift" class="card open-card" aria-labelledby="open-title">
      <div v-if="lastClosed" class="result" :class="`result--${differenceKind(lastClosed.differenceCents ?? 0)}`" role="status">
        <CheckCircle2 :size="20" aria-hidden="true" />
        <div>
          <strong>Schicht {{ reference.shift(lastClosed.shiftId) }} abgeschlossen</strong>
          <p>
            Soll {{ formatEuro(lastClosed.expectedCents ?? 0) }} · Ist {{ formatEuro(lastClosed.countedCents ?? 0) }} ·
            {{ DIFFERENCE_LABELS[differenceKind(lastClosed.differenceCents ?? 0)] }}
            <strong class="last-difference">{{ formatSignedEuro(lastClosed.differenceCents ?? 0) }}</strong>
          </p>
        </div>
      </div>
      <OperatorSwitch v-if="lastClosed" handover :disabled="busy"
        @selected="openingCounts = undefined; openingText = centsToEuroInput(lastClosed.countedCents ?? 0)" />
      <h3 id="open-title"><PlayCircle :size="20" aria-hidden="true" /> Schicht eröffnen</h3>
      <p class="muted">Keine Schicht offen. Zählen Sie das Wechselgeld in der Lade und tragen Sie den Anfangsbestand ein.</p>
      <form class="field-row" @submit.prevent="open">
        <label class="field">
          <span>Wechselgeld (Anfangsbestand) in €</span>
          <input
            v-model="openingText"
            class="ui-field money-input opening-input" @input="openingCounts = undefined"
            type="text"
            inputmode="decimal"
            autocomplete="off"
            placeholder="0,00"
            :disabled="busy"
            :aria-invalid="openingInvalid"
          >
        </label>
        <div class="presets" role="group" aria-label="Schnellauswahl Wechselgeld">
          <button
            v-for="preset in OPENING_PRESETS"
            :key="preset"
            type="button"
            class="ui-button ui-secondary chip"
            :disabled="busy"
            @click="openingCounts = undefined; openingText = centsToEuroInput(preset)"
          >
            {{ formatEuro(preset) }}
          </button>
        </div>
        <button type="submit" class="ui-button ui-primary primary-button open-button" :disabled="staff?.required.value || busy || openingCents === null">
          <PlayCircle :size="19" aria-hidden="true" /> {{ busy ? 'Wird gespeichert …' : 'Schicht eröffnen' }}
        </button>
      </form>
      <CashCount :counts="openingCounts" :disabled="busy" @apply="(rows, total) => { openingCounts = rows; openingText = centsToEuroInput(total) }" />
      <p v-if="openingInvalid" class="field-error" role="alert">Bitte einen Betrag zwischen 0,00 und 100.000,00 € eingeben.</p>
    </section>

    <!-- Offene Schicht -->
    <div v-else class="shift-grid">
      <section class="card" aria-labelledby="balance-title">
        <header class="card-head">
          <h3 id="balance-title"><Wallet :size="20" aria-hidden="true" /> Kassenstand {{ reference.shift(shift.shiftId) }}</h3>
          <p class="muted">Offen seit {{ formatViennaDateTime(shift.openedAt) }}</p>
        </header>
        <p v-if="shift.drawer?.total">Ladenöffnungen {{ shift.drawer.total }} · mit Beleg {{ shift.drawer.withSale }} · ohne Beleg {{ shift.drawer.manual }}</p>
        <dl class="balance">
          <div><dt>Anfangsbestand</dt><dd class="bal-opening">{{ formatEuro(shift.totals.openingCents) }}</dd></div>
          <div><dt>+ Einlagen</dt><dd class="bal-deposit">{{ formatEuro(shift.totals.depositCents) }}</dd></div>
          <div><dt>− Entnahmen</dt><dd class="bal-withdrawal">{{ formatEuro(shift.totals.withdrawalCents) }}</dd></div>
          <div><dt>+ Barverkäufe</dt><dd class="bal-sales">{{ formatEuro(shift.totals.cashSalesCents) }}</dd></div>
          <div><dt>− Barerstattungen (Storno)</dt><dd class="bal-refunds">{{ formatEuro(shift.totals.cashRefundCents) }}</dd></div>
          <div v-if="shift.totals.tipCents"><dt>Bartrinkgeld</dt><dd>{{ formatSignedEuro(shift.totals.tipCents) }}</dd></div>
          <div v-if="shift.totals.foreignCents"><dt>− Fremdwährung</dt><dd>{{ formatEuro(shift.totals.foreignCents) }}</dd></div>
          <div v-for="(h, code) in shift.foreign" :key="code"><dt>Soll {{ code }}</dt><dd>{{ centsToEuroInput(h.units) }}</dd></div>
          <div class="balance-total"><dt>= Sollbestand</dt><dd class="bal-expected">{{ formatEuro(shift.totals.expectedCents) }}</dd></div>
        </dl>
        <p v-if="shift.openCardRefundCents" class="warning">Kartenerstattungen offen · {{ formatEuro(shift.openCardRefundCents) }}</p>
        <p v-if="totalsInconsistent" class="field-error" role="alert">
          Die gelieferten Teilsalden ergeben nicht den Sollbestand. Bitte Journal prüfen.
        </p>
        <div v-if="shift.movements.length" class="movement-list">
          <h4>Bewegungen dieser Schicht</h4>
          <ul>
            <li v-for="movement in shift.movements" :key="movement.movementId">
              <span>{{ reference.movement(movement.movementId) }} · {{ MOVEMENT_LABELS[movement.kind] }} · <bdi>{{ movement.reason }}</bdi></span>
              <strong :class="movement.kind === 'withdrawal' ? 'neg' : 'pos'">{{ formatSignedEuro(movementSignedCents(movement)) }}</strong>
            </li>
          </ul>
        </div>
        <button type="button" class="ui-button ui-secondary secondary-button" :disabled="busy" @click="emit('movement')">
          Einlage oder Entnahme buchen
        </button>
      </section>

      <section class="card close-card" aria-labelledby="close-title">
        <h3 id="close-title"><LockKeyhole :size="20" aria-hidden="true" /> Kassensturz</h3>
        <p v-if="!closing" class="muted">
          Zählen Sie am Schichtende das Bargeld in der Lade und schließen Sie die Schicht ab.
        </p>
        <button v-if="!closing" type="button" class="ui-button ui-primary primary-button start-close" :disabled="busy" @click="startClose">
          <LockKeyhole :size="19" aria-hidden="true" /> Schicht abschließen
        </button>
        <form v-else class="close-form" @submit.prevent="close">
          <label class="field">
            <span>Gezählter Istbestand in €</span>
            <input
              v-model="countedText"
              class="ui-field money-input counted-input" @input="closingCounts = undefined"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              placeholder="0,00"
              :disabled="busy"
              :aria-invalid="countedInvalid"
            >
          </label>
          <CashCount :counts="closingCounts" :disabled="busy"
            @apply="(rows, total) => { closingCounts = rows; countedText = centsToEuroInput(total); confirmClose = false }" />
          <label v-for="(h, code) in shift.foreign" :key="code" class="field">
            Gezählte {{ code }} (Soll {{ centsToEuroInput(h.units) }}) · vollständig entnehmen
            <input class="ui-field" v-model="foreignText[code]" inputmode="decimal" :disabled="busy">
          </label>
          <p v-if="countedInvalid" class="field-error" role="alert">Bitte einen gültigen Betrag eingeben.</p>
          <dl class="balance compare">
            <div><dt>Sollbestand</dt><dd>{{ formatEuro(expectedCents) }}</dd></div>
            <div><dt>Istbestand</dt><dd>{{ countedCents === null ? '–' : formatEuro(countedCents) }}</dd></div>
            <div
              v-if="differenceCents !== null"
              class="difference"
              :class="`difference--${differenceKind(differenceCents)}`"
              role="status"
            >
              <dt>{{ DIFFERENCE_LABELS[differenceKind(differenceCents)] }}</dt>
              <dd class="difference-value">{{ formatSignedEuro(differenceCents) }}</dd>
            </div>
          </dl>
          <p v-if="differenceCents !== null && differenceCents !== 0" class="warning">
            <TriangleAlert :size="17" aria-hidden="true" />
            Die Differenz wird mit dem Abschluss dauerhaft gespeichert. Bitte vorher nachzählen.
          </p>
          <label class="confirm-check">
            <input class="ui-check" v-model="confirmClose" type="checkbox" :disabled="staff?.required.value || busy || countedCents === null">
            Ich habe den Bargeldbestand gezählt und schließe die Schicht verbindlich ab.
          </label>
          <div class="actions">
            <button type="button" class="ui-button ui-secondary secondary-button cancel-close" :disabled="busy" @click="cancelClose">Abbrechen</button>
            <button
              type="submit"
              class="ui-button ui-danger danger-button confirm-close"
              :disabled="staff?.required.value || busy || foreignCounts === null || countedCents === null || !confirmClose"
            >
              {{ busy ? 'Wird gespeichert …' : 'Abschluss bestätigen' }}
            </button>
          </div>
        </form>
      </section>
    </div>

    <section class="card history" aria-labelledby="history-title">
      <h3 id="history-title">Frühere Abschlüsse</h3>
      <p v-if="ops.historyError.value" class="muted">Abschlüsse nicht verfügbar.</p>
      <p v-else-if="!historyLoaded" class="muted">Wird geladen …</p>
      <p v-else-if="history.length === 0" class="muted">Noch keine abgeschlossenen Schichten.</p>
      <ShiftTable v-else :shifts="history" />
    </section>
  </div>
</template>

<style scoped src="./operations.css"></style>

<style scoped>
.close-form { position: relative; }
.close-form .counted-input { width: calc(100% - 122px); }
.close-form :deep(.count-open) { position: absolute; right: 0; top: 24px; width: 114px; }
</style>
