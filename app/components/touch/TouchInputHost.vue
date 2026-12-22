<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { writeKey, type Field } from './input'
import NumPad from './NumPad.vue'
import TouchKeyboard from './TouchKeyboard.vue'
import type { Settings } from '../operations/types'

const props = defineProps<{ mode?: Settings['keyboard'] }>()
const target = shallowRef<Field>()
const dock = ref<HTMLElement>()
const structured = computed(() => target.value?.type === 'date' || target.value?.type === 'time')
// Native Datumsfelder nehmen nur vollständige ISO-Werte an.
const digits = ref<string>()
const invalid = ref(false)

function finish() {
  const field = target.value
  if (!field) return
  if (structured.value && digits.value !== undefined) {
    const raw = digits.value
    const date = field.type === 'date'
    const value = !raw ? '' : date
      ? [raw.slice(4), raw.slice(2, 4), raw.slice(0, 2)].join('-')
      : [raw.slice(0, 2), raw.slice(2)].join(':')
    const probe = field.cloneNode() as HTMLInputElement
    probe.value = value
    if (raw && (raw.length !== (date ? 8 : 4) || probe.value !== value || !probe.checkValidity())) {
      invalid.value = true
      return
    }
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(field, value)
    field.dispatchEvent(new Event('input', { bubbles: true }))
    field.dispatchEvent(new Event('change', { bubbles: true }))
  }
  field.blur()
}
let touchTarget: EventTarget | null = null
let shifted: HTMLElement | null = null
let observer: MutationObserver | undefined

function resetPosition() {
  shifted?.style.removeProperty('translate')
  shifted = null
}
function close() {
  observer?.disconnect()
  resetPosition()
  digits.value = undefined
  invalid.value = false
  target.value = undefined
}
function reveal() {
  const field = target.value
  if (!field || !dock.value) return
  resetPosition()
  field.scrollIntoView?.({ block: 'center', inline: 'nearest', behavior: 'instant' })
  // Bei festen Dialogen reicht der Scrollweg am Ende des Formulars nicht immer.
  const excess = field.getBoundingClientRect().bottom + 10 - dock.value.getBoundingClientRect().top
  if (excess > 0) {
    shifted = field.closest<HTMLElement>('[role="dialog"], [role="alertdialog"], .gate') ?? field.parentElement
    shifted?.style.setProperty('translate', '0 -' + excess + 'px')
  }
}
function activate(element: EventTarget | null) {
  close()
  if (!(element instanceof HTMLInputElement || element instanceof HTMLTextAreaElement)
    || element.disabled || element.readOnly || element.hasAttribute('data-inline-pad')
    || !['date', 'time', 'text', 'textarea', 'tel', 'number', 'password', 'search', 'url', 'email'].includes(element.type)
    || props.mode === 'off' || (props.mode !== 'always' && touchTarget !== element)) return
  target.value = element
  observer = new MutationObserver(() => {
    if (!element.isConnected || element.disabled || element.closest('[inert]')) close()
  })
  observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['disabled', 'inert'] })
  void nextTick(reveal)
}
function pointer(event: PointerEvent) {
  if (dock.value?.contains(event.target as Node)) return
  touchTarget = ['touch', 'pen'].includes(event.pointerType) ? event.target : null
  if (event.target === document.activeElement) activate(event.target)
}
function focus(event: FocusEvent) {
  activate(event.target)
  touchTarget = null
}
function press(key: string) {
  const field = target.value
  if (!field || document.activeElement !== field) return close()
  if (structured.value) {
    invalid.value = false
    const input = digits.value ?? ''
    digits.value = key === 'Löschen' ? '' : key === '←' ? input.slice(0, -1)
      : (input + key).slice(0, field.type === 'date' ? 8 : 4)
    return
  }
  if (key === 'Enter' && field instanceof HTMLInputElement) return field.blur()
  writeKey(field, key === 'Enter' ? '\n' : key)
  void nextTick(reveal)
}
watch(() => props.mode, () => activate(document.activeElement))
onMounted(() => {
  document.addEventListener('pointerdown', pointer, true)
  document.addEventListener('focusin', focus, true)
  document.addEventListener('focusout', close, true)
  window.addEventListener('resize', reveal)
  activate(document.activeElement)
})
onUnmounted(() => {
  document.removeEventListener('pointerdown', pointer, true)
  document.removeEventListener('focusin', focus, true)
  document.removeEventListener('focusout', close, true)
  window.removeEventListener('resize', reveal)
  close()
})
</script>

<template>
  <Teleport to="body">
    <aside v-if="target" ref="dock" class="input-dock" aria-label="Bildschirmtastatur" @pointerdown.prevent @mousedown.prevent>
      <div v-if="structured" class="calendar">
        {{ target.type === 'date' ? 'TTMMJJJJ' : 'HHMM' }}
        <strong>{{ digits ?? target.value }}</strong>
        <span v-if="invalid" role="alert">Eingabe prüfen</span>
      </div>
      <NumPad v-if="structured || ['decimal', 'numeric'].includes(target.inputMode)" :integer="structured || target.inputMode === 'numeric'" @press="press" />
      <TouchKeyboard v-else @press="press" />
      <button class="ui-button ui-primary" type="button" tabindex="-1" @click="finish">Fertig</button>
    </aside>
  </Teleport>
</template>

<style scoped>
.input-dock {
  color: var(--ink, #122840);
  font-family: 'DM Sans Variable', system-ui, sans-serif;
  font-variant-numeric: tabular-nums;
  position: fixed;
  inset: auto 0 0;
  z-index: 10000;
  background: #dce6f3;
  box-shadow: 0 -4px 20px #12284033;
  padding: 8px;
  display: flex;
  justify-content: center;
  gap: 8px;
}
.calendar { display: grid; align-content: center; gap: 8px; font-size: 1.2rem; min-width: 154px; }
.keyboard { width: min(85vw, 1060px); }
.num-pad { width: 380px; }
.calendar [role=alert] { color: #b42318; font-size: 1rem; font-weight: 750; }
.input-dock > button { border-radius: 10px; font-size: 1.1rem; padding: 12px; min-width: 84px; }
</style>
