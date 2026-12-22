<script setup lang="ts">
import { ref, nextTick } from 'vue'
import { createRequestId } from '../../domain/register'
import { labels, type Kind } from './time'
import { useStaff, type Employee } from './staff'
import NumPad from '../touch/NumPad.vue'
import { writeKey } from '../touch/input'

defineProps<{ disabled?: boolean, handover?: boolean }>()
const emit = defineEmits<{ selected: [] }>()
const staff = useStaff()
const dialog = ref<HTMLDialogElement>()
const selected = ref<Employee>()
const field = ref<HTMLInputElement>()
const pin = ref('')
const error = ref('')
const busy = ref(false)

async function record(kind: Kind) {
  const id = staff?.operator.value?.id
  if (!id || !staff?.api?.time || busy.value) return
  busy.value = true
  error.value = ''
  try {
    await staff.api.time.record({ employeeId: id, recordedById: id, requestId: createRequestId(), kind })
  } catch (problem) {
    error.value = typeof problem === 'string' ? problem : 'Zeitbuchung prüfen.'
  } finally {
    await staff.refresh()
    busy.value = false
  }
}
function reset() {
  error.value = pin.value = ''
  selected.value = undefined
}
async function select(person: Employee) {
  if (busy.value) return
  reset()
  selected.value = person
  if (!person.hasPin) return login()
  await nextTick()
  field.value?.focus()
}
async function login() {
  if (!staff || !selected.value || busy.value) return
  busy.value = true
  try {
    await staff.choose(selected.value, pin.value)
    dialog.value?.close()
    emit('selected')
  } catch (problem) {
    error.value = typeof problem === 'string' ? problem : 'Anmeldung fehlgeschlagen.'
  } finally {
    pin.value = ''
    busy.value = false
  }
}
</script>

<template>
  <button v-if="staff?.people.value.length" type="button" class="operator ui-button ui-secondary" :class="{ handover }" :disabled="disabled"
    @click="reset(); dialog?.showModal()">{{ handover ? 'Schicht übergeben' : staff.operator.value?.name ?? 'Bediener wählen' }}</button>
  <dialog v-if="staff" ref="dialog" aria-label="Bediener wählen" @close="reset" @cancel="busy && $event.preventDefault()" @keydown.stop>
    <h2>Bediener wählen</h2>
    <section v-if="staff.operator.value && staff.api?.time && !selected && !handover">
      <p>{{ staff.operator.value.name }} · {{ staff.clock.value?.text ?? 'Zeitstatus unklar' }}</p>
      <button class="ui-button ui-secondary" v-for="kind in staff.clock.value?.actions" :key="kind" :disabled="busy" @click="record(kind)">{{ labels[kind] }}</button>
      <button class="ui-button ui-secondary" v-if="!staff.clock.value" :disabled="busy" @click="staff.refresh()">Status prüfen</button>
    </section>
    <div class="tiles">
      <template v-for="person in staff.people.value" :key="person.id">
        <button class="ui-button ui-secondary ui-choice" :aria-pressed="selected?.id === person.id" v-if="person.active" type="button" :disabled="busy" @click="select(person)">{{ person.name }}</button>
      </template>
    </div>
    <form v-if="selected?.hasPin" @submit.prevent="login">
      <label>PIN für {{ selected.name }}
        <input class="ui-field" ref="field" v-model="pin" type="password" maxlength="6" inputmode="numeric" data-inline-pad autocomplete="off" :disabled="busy">
      </label>
      <NumPad integer :disabled="busy" @press="field && writeKey(field, $event)" />
      <button class="ui-button ui-primary" type="submit" :disabled="busy || pin.length < 4">Anmelden</button>
    </form>
    <p v-if="error" role="alert">{{ error }}</p>
    <button class="ui-button ui-secondary" type="button" :disabled="busy" @click="dialog?.close()">Schließen</button>
  </dialog>
</template>

<style scoped>
.topbar > button.operator {
  max-width: 180px;
  padding-inline: 14px;
  border-radius: 10px;
  overflow: hidden;
  white-space: nowrap;
  text-overflow: ellipsis;
  display: block;
  background: #203d5c;
  border-color: #47617e;
  color: white;
  font-weight: 650;
}
dialog { width: min(460px, 85vw); color: var(--ink, #122840); border-radius: 16px; border: none; }
dialog button { overflow-wrap: anywhere; }
dialog section { margin-block: 12px; }
dialog section button { margin: 6px 6px 0 0; }
dialog::backdrop { background: #12284099; }
.tiles { display: grid; grid-template-columns: 1fr 1fr; max-height: 18vh; overflow: auto; gap: 8px; padding: 5px; margin: 7px -5px; }
form { display: grid; gap: 8px; margin-bottom: 8px; }
label { display: grid; gap: 4px; }
[role=alert] { color: #a1251d; }
</style>
