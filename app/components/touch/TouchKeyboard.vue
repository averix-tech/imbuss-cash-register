<script setup lang="ts">
import { ref } from 'vue'
const emit = defineEmits<{ press: [key: string] }>()
const shift = ref(false)
const symbols = ref(false)
const letters = ['qwertzuiopü', 'asdfghjklöä', 'yxcvbnmß,.-']
const signs = ['1234567890€', '!?"§$%&/()=', '@#+*:_;<>[]', '{}|~^°´\u0060\\\'–']
function label(key: string) {
  return shift.value && key !== 'ß' ? key.toLocaleUpperCase('de-AT') : key
}
function type(key: string) {
  emit('press', label(key))
  shift.value = false
}
</script>

<template>
  <div class="keyboard" @pointerdown.prevent @mousedown.prevent>
    <div v-for="row in symbols ? signs : letters" :key="row">
      <button v-for="key in row" :key="key" tabindex="-1" type="button" @click="type(key)">{{ label(key) }}</button>
    </div>
    <div>
      <button type="button" tabindex="-1" @click="symbols = !symbols; shift = false">{{ symbols ? 'ABC' : '123 ?!' }}</button>
      <button v-if="!symbols" type="button" tabindex="-1" :aria-pressed="shift" @click="shift = !shift">Umschalt</button>
      <button class="space" type="button" tabindex="-1" @click="type(' ')">Leertaste</button>
      <button type="button" tabindex="-1" @click="emit('press', '←')">←</button>
      <button type="button" tabindex="-1" @click="emit('press', 'Enter')">Enter</button>
    </div>
  </div>
</template>

<style scoped>
.keyboard { display: grid; gap: 5px; }
.keyboard > div { display: flex; gap: 5px; }
button { flex: 1; min-height: 52px; min-width: 52px; color: #122840; border-radius: 9px; border: 1px solid #b5c6db; background: white; font: 650 1.1rem system-ui; touch-action: manipulation; }
button.space { flex: 3; }
button:active, button[aria-pressed=true] { background: #c6dfff; }
</style>
