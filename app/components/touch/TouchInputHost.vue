<script setup lang="ts">
import { nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from 'vue'
import { writeKey, type Field } from './input'
import NumPad from './NumPad.vue'
import TouchKeyboard from './TouchKeyboard.vue'
import type { Settings } from '../operations/types'

const props = defineProps<{ mode?: Settings['keyboard'] }>()
const target = shallowRef<Field>()
const dock = ref<HTMLElement>()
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
    || !['text', 'textarea', 'tel', 'number', 'password', 'search', 'url', 'email'].includes(element.type)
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
      <NumPad v-if="['decimal', 'numeric'].includes(target.inputMode)" :integer="target.inputMode === 'numeric'" @press="press" />
      <TouchKeyboard v-else @press="press" />
      <button type="button" tabindex="-1" @click="target.blur()">Fertig</button>
    </aside>
  </Teleport>
</template>

<style scoped>
.input-dock { position: fixed; inset: auto 0 0; z-index: 10000; background: #dce6f3; box-shadow: 0 -4px 20px #12284033; padding: 8px; display: flex; justify-content: center; gap: 8px; }
.keyboard { width: min(85vw, 1060px); }
.num-pad { width: 380px; }
.input-dock > button { border-radius: 10px; background: #175cd3; color: white; border: none; font: 650 1.1rem system-ui; padding: 12px; min-width: 84px; touch-action: manipulation; }
</style>
