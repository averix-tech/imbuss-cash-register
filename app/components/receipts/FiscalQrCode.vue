<script setup lang="ts">
import { computed } from 'vue'
import { qrPath, type QrMatrix } from './fiscalQr'

const props = defineProps<{ matrix: QrMatrix, label: string }>()
const path = computed(() => qrPath(props.matrix))
</script>

<template>
  <svg
    class="fiscal-qr"
    :viewBox="`0 0 ${matrix.size} ${matrix.size}`"
    :data-modules="matrix.size"
    role="img"
    :aria-label="label"
    shape-rendering="crispEdges"
    xmlns="http://www.w3.org/2000/svg"
  >
    <rect width="100%" height="100%" fill="#fff" />
    <path :d="path" fill="#000" />
  </svg>
</template>

<style scoped>
.fiscal-qr {
  display: block;
  width: 100%;
  height: auto;
  aspect-ratio: 1;
  background: #fff;
}
</style>
