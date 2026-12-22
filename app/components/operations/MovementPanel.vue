<script setup lang="ts">
import { useStaff } from '../staff/staff'
import OperatorSwitch from '../staff/OperatorSwitch.vue'
import { ArrowDownToLine, ArrowUpFromLine, Wallet } from '@lucide/vue'
import { computed, ref, watch } from 'vue'
import { formatEuro, MAX_NOTE_LENGTH } from '../../domain/register'
import { trimVisibleText } from '../../domain/visibleText'
import { parseEuroToCents } from '../register/euro'
import {
  formatSignedEuro,
  formatViennaDateTime,
  MOVEMENT_LABELS,
  movementSignedCents,
  ref as reference,
} from './operations'
import type { CashMovementKind } from './types'
import type { Operations } from './useOperations'

const props = defineProps<{ ops: Operations }>()
const emit = defineEmits<{ openShift: [] }>()

const { shift, shiftLoaded, busy } = props.ops

const REASONS: Record<CashMovementKind, string[]> = {
  deposit: ['Wechselgeld nachgelegt', 'Münzrollen'],
  withdrawal: ['Bankeinzahlung', 'Wareneinkauf', 'Abschöpfung'],
}

const kind = ref<CashMovementKind>('withdrawal')
const amountText = ref('')
const reason = ref('')

watch(() => shift.value?.shiftId, () => {
  amountText.value = reason.value = ''
  kind.value = 'withdrawal'
})

const amountCents = computed(() => {
  const cents = parseEuroToCents(amountText.value)
  return cents !== null && cents > 0 && cents <= 10_000_000 ? cents : null
})
const amountInvalid = computed(() => amountText.value.trim() !== '' && amountCents.value === null)
const reasonControl = computed(() => Array.from(reason.value).some(c => /\p{Cc}/u.test(c) && !'\r\n\t'.includes(c)))
const trimmedReason = computed(() => reasonControl.value ? null : trimVisibleText(reason.value))
const exceedsCash = computed(() =>
  kind.value === 'withdrawal' && amountCents.value !== null && !!shift.value
  && amountCents.value > shift.value.totals.expectedCents,
)
const staff = useStaff()
const canSubmit = computed(() =>
  !staff?.required.value &&
  !busy.value && !!shift.value && amountCents.value !== null && trimmedReason.value !== null
  && trimmedReason.value.length <= MAX_NOTE_LENGTH && !exceedsCash.value,
)
const afterCents = computed(() => {
  if (!shift.value || amountCents.value === null) return null
  return shift.value.totals.expectedCents + movementSignedCents({ kind: kind.value, amountCents: amountCents.value })
})

function choose(next: CashMovementKind): void {
  if (busy.value) return
  kind.value = next
}

async function submit(): Promise<void> {
  if (!canSubmit.value || amountCents.value === null || trimmedReason.value === null) return
  if (await props.ops.cashMovement(kind.value, amountCents.value, trimmedReason.value)) {
    amountText.value = ''
    reason.value = ''
  }
}
</script>

<template>
  <div class="panel">
    <p v-if="!shiftLoaded" class="muted">Schicht wird geladen …</p>
    <section v-else-if="!shift" class="card">
      <h3>Keine Schicht offen</h3>
      <p class="muted">Einlagen und Entnahmen werden immer einer offenen Schicht zugeordnet.</p>
      <button type="button" class="ui-button ui-primary primary-button" :disabled="busy" @click="emit('openShift')">Zur Schichteröffnung</button>
    </section>

    <div v-else class="shift-grid">
      <section class="card" aria-labelledby="movement-title">
        <h3 id="movement-title">Kassenbewegung buchen</h3>
        <div class="kind-toggle" role="radiogroup" aria-label="Art der Bewegung">
          <button
            type="button"
            role="radio"
            class="ui-button ui-secondary ui-choice kind-button kind-deposit"
            :aria-checked="kind === 'deposit'"
            :disabled="busy"
            @click="choose('deposit')"
          >
            <ArrowDownToLine :size="22" aria-hidden="true" />
            <span><strong>Einlage</strong><small>Geld in die Lade</small></span>
          </button>
          <button
            type="button"
            role="radio"
            class="ui-button ui-secondary ui-choice kind-button kind-withdrawal"
            :aria-checked="kind === 'withdrawal'"
            :disabled="busy"
            @click="choose('withdrawal')"
          >
            <ArrowUpFromLine :size="22" aria-hidden="true" />
            <span><strong>Entnahme</strong><small>Geld aus der Lade</small></span>
          </button>
        </div>

        <form class="close-form" @submit.prevent="submit">
          <label class="field">
            <span>Betrag in €</span>
            <input
              v-model="amountText"
              class="ui-field money-input movement-amount"
              type="text"
              inputmode="decimal"
              autocomplete="off"
              placeholder="0,00"
              :disabled="busy"
              :aria-invalid="amountInvalid || exceedsCash"
            >
          </label>
          <p v-if="amountInvalid" class="field-error" role="alert">Bitte einen Betrag von 0,01 bis 100.000,00 € eingeben.</p>
          <p v-else-if="exceedsCash" class="field-error" role="alert">
            Entnahme übersteigt den Sollbestand von {{ formatEuro(shift.totals.expectedCents) }}.
          </p>

          <label class="field">
            <span>Grund (Pflichtfeld)</span>
            <textarea
              v-model="reason"
              class="ui-field movement-reason"
              :aria-invalid="reasonControl"
              rows="2"
              :maxlength="MAX_NOTE_LENGTH"
              :disabled="busy"
              placeholder="z. B. Bankeinzahlung"
            />
          </label>
          <div class="presets" role="group" aria-label="Häufige Gründe">
            <button v-for="text in REASONS[kind]" :key="text" type="button" class="ui-button ui-secondary chip" :disabled="busy" @click="reason = text">
              {{ text }}
            </button>
          </div>
          <p v-if="reasonControl" class="field-error" role="alert">Grund enthält ungültige Steuerzeichen.</p>

          <OperatorSwitch v-if="staff?.required.value" :disabled="busy" />
          <button type="submit" class="ui-button ui-primary primary-button movement-submit" :disabled="!canSubmit">
            {{ busy ? 'Wird gespeichert …' : `${MOVEMENT_LABELS[kind]} buchen` }}
          </button>
        </form>
      </section>

      <section class="card" aria-labelledby="movement-balance-title">
        <h3 id="movement-balance-title"><Wallet :size="20" aria-hidden="true" /> {{ reference.shift(shift.shiftId) }}</h3>
        <dl class="balance">
          <div><dt>Sollbestand jetzt</dt><dd class="bal-expected">{{ formatEuro(shift.totals.expectedCents) }}</dd></div>
          <div v-if="afterCents !== null" class="balance-total">
            <dt>Nach Buchung</dt><dd class="bal-after">{{ formatEuro(afterCents) }}</dd>
          </div>
        </dl>
        <h4>Bisherige Bewegungen</h4>
        <ul class="movement-list">
          <li>
            <span>{{ formatViennaDateTime(shift.openedAt) }}<br>Anfangsbestand</span>
            <strong>{{ formatEuro(shift.openingCents) }}</strong>
          </li>
          <li v-for="movement in shift.movements" :key="movement.movementId">
            <span>
              {{ reference.movement(movement.movementId) }} · {{ formatViennaDateTime(movement.createdAt) }}<br>
              {{ MOVEMENT_LABELS[movement.kind] }}: <bdi>{{ movement.reason }}</bdi>
            </span>
            <strong :class="movement.kind === 'withdrawal' ? 'neg' : 'pos'">{{ formatSignedEuro(movementSignedCents(movement)) }}</strong>
          </li>
        </ul>
      </section>
    </div>
  </div>
</template>

<style scoped src="./operations.css"></style>
