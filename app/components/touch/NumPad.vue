<script setup lang="ts">
defineProps<{ disabled?: boolean, integer?: boolean }>()
const emit = defineEmits<{ press: [key: string] }>()
</script>

<template>
  <div class="num-pad" role="group" aria-label="Ziffernblock" @pointerdown.prevent @mousedown.prevent>
    <button class="ui-key" v-for="key in ['7', '8', '9', '←', '4', '5', '6', 'C', '1', '2', '3', ',', '0', '00']" :key="key"
      type="button" :disabled="disabled || (integer && key === ',')" tabindex="-1"
      @click="emit('press', key === 'C' ? 'Löschen' : key)">{{ key }}</button>
  </div>
</template>

<style scoped>
.num-pad { display: grid; grid-template-columns: repeat(4, minmax(52px, 1fr)); gap: 5px; }
.num-pad button { font-size: 1.2rem; background: #f3f7fc; }
button:nth-last-child(-n+2) { grid-column: span 2; }
</style>
