<script setup lang="ts">
import { ref } from 'vue'
import { createRequestId } from '../../domain/register'
import { useStaff, type Employee } from './staff'
import OperatorSwitch from './OperatorSwitch.vue'

const staff = useStaff()
const emit = defineEmits<{ busy: [value: boolean], changed: [] }>()
const busy = ref(false)
const error = ref('')
const draft = ref<Employee>()
const pin = ref('')
const removePin = ref(false)
function edit(employee?: Employee) {
  removePin.value = false
  error.value = pin.value = ''
  draft.value = employee ? { ...employee } : {
    id: createRequestId(), name: '', role: staff?.people.value.length ? 'mitarbeiter' : 'leitung', active: true, hasPin: false,
  }
}
async function save() {
  if (!staff?.api || !staff.manager.value || busy.value || !draft.value) return
  busy.value = true
  emit('busy', true)
  error.value = ''
  try {
    const { id, name, active, role } = draft.value
    await staff.api.save({ requestId: createRequestId(), id, name, active, role, pin: removePin.value ? '' : pin.value || undefined })
    if (staff.id.value === id) staff.id.value = undefined
    draft.value = undefined
    await staff.load()
    emit('changed')
  } catch (problem) {
    error.value = typeof problem === 'string' ? problem : 'Mitarbeiterdaten prüfen und neu laden.'
  } finally {
    pin.value = ''
    busy.value = false
    emit('busy', false)
  }
}
</script>

<template>
  <section v-if="staff" class="card staff">
    <h3>Mitarbeiter</h3>
    <OperatorSwitch :disabled="busy" />
    <p v-if="!staff.manager.value">Zur Verwaltung bitte eine Leitung anmelden.</p>
    <div class="people">
      <button class="ui-button ui-secondary ui-choice" :aria-pressed="draft?.id === person.id" v-for="person in staff.people.value" :key="person.id" :disabled="busy || !staff.manager.value" @click="edit(person)">
        {{ person.name }} · {{ person.role === 'leitung' ? 'Leitung' : 'Mitarbeiter' }}{{ person.active ? '' : ' · inaktiv' }}
      </button>
      <button class="ui-button ui-secondary" v-if="staff.manager.value" :disabled="busy" @click="edit()">+ Mitarbeiter</button>
    </div>
    <form v-if="draft && staff.manager.value" @submit.prevent="save">
      <label>Name <input class="ui-field" v-model.trim="draft.name" required maxlength="40"></label>
      <label>Rolle
        <select class="ui-select" v-model="draft.role" :disabled="!staff.people.value.length">
          <option value="leitung">Leitung</option><option value="mitarbeiter">Mitarbeiter</option>
        </select>
      </label>
      <label>PIN (4–6 Ziffern, optional)
        <input class="ui-field" v-model="pin" type="password" inputmode="numeric" pattern="[0-9]{4,6}" maxlength="6" autocomplete="new-password"
          :disabled="removePin" :placeholder="draft.hasPin ? 'Unverändert' : 'Ohne PIN'">
      </label>
      <label v-if="draft.hasPin" class="ui-choice"><input class="ui-check" v-model="removePin" type="checkbox"> PIN entfernen</label>
      <label class="ui-choice"><input class="ui-check" v-model="draft.active" type="checkbox"> Aktiv</label>
      <div class="actions">
        <button class="ui-button ui-primary" type="submit" :disabled="busy || !draft.name">Speichern</button>
        <button class="ui-button ui-secondary" type="button" :disabled="busy" @click="draft = undefined; pin = ''">Abbrechen</button>
      </div>
    </form>
    <p v-if="error" role="alert">{{ error }}</p>
  </section>
</template>

<style scoped>
.people { display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr)); gap: 12px; margin-top: 16px; align-items: end; }
.people button { overflow-wrap: anywhere; }
form { display: flex; flex-wrap: wrap; align-items: end; gap: 12px; }
.actions { display: flex; gap: 12px; margin-left: auto; }
label:not(.ui-choice) { flex: 1 1 200px; display: grid; gap: 4px; min-width: 0; }
</style>
