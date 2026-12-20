<script setup lang="ts">
import { computed } from 'vue'
import { monogramOf, resolveButtonArt } from '../catalog/productArt'

/** art: manuell gewähltes Symbol oder 'auto'; fehlt es, gilt die automatische Zuordnung. */
const props = defineProps<{ productId: string, name?: string, art?: string }>()

const art = computed(() => resolveButtonArt(props.productId, props.name, props.art))
const initial = computed(() => monogramOf(props.name ?? props.productId))
</script>

<template>
  <svg viewBox="0 0 64 64" :data-art="art" aria-hidden="true" fill="none" stroke="#74381f" stroke-width="2" stroke-linejoin="round" stroke-linecap="round">
    <g v-if="art === 'kaesekrainer'" transform="rotate(-32 32 32)">
      <path d="M8 27 3 19l9 1m40 0 9-1-5 8" fill="#db6437"/>
      <path d="M8 36C-2 23 10 14 19 22Q32 33 45 22C54 14 66 23 56 36Q32 56 8 36Z" fill="#d9502c"/>
      <path d="M10 26q3-4 8 1t12 5" stroke="#ffb05b" stroke-width="4"/>
      <path d="m22 34 3 7m7-7 3 7m7-10 3 7" stroke-width="3"/>
    </g>
    <g v-else-if="art === 'bosna'" transform="rotate(-35 32 32)">
      <rect x="4" y="13" width="56" height="32" rx="14" fill="#ffb544"/>
      <rect x="2" y="21" width="60" height="20" rx="10" fill="#cb4321"/>
      <path d="M10 31c7 0 5-7 11-7s3 7 11 7 5-7 11-7 5 7 10 7" stroke="#ffdf53" stroke-width="4"/>
      <rect x="4" y="34" width="56" height="17" rx="8.5" fill="#ffbe56"/>
      <path d="M12 39h35" stroke="#ffeab0" stroke-width="4"/>
    </g>
    <g v-else-if="art === 'duerum' || art === 'falafel-duerum'" transform="rotate(32 32 32)">
      <path d="M15 22q-5-13 6-12 5-12 13-3 14-7 13 7 9 2 0 11Z" fill="#91bd48"/>
      <circle cx="23" cy="17" r="6" fill="#ed523b"/>
      <circle cx="40" cy="15" r="7" :fill="art === 'duerum' ? '#b4562e' : '#9d7524'"/>
      <path d="m31 15 3-5m10 11 5-3" stroke="#fff5c9" stroke-width="4"/>
      <path d="m15 19 34 3-6 33q-1 5-6 5H25q-5 0-5-5Z" fill="#ffe5ae"/>
      <path d="M15 19q17-1 30 25l-2 11q-1 5-6 5H25q-5 0-5-5Z" fill="#fff3d4"/>
      <path d="m19 39 26 6-2 10q-1 5-6 5H25q-5 0-5-5Z" :fill="art === 'duerum' ? '#fa865e' : '#75bb75'"/>
      <path d="m23 26 2 1m3 5 2 1m11-5 1-1" stroke="#d98f3b"/>
    </g>
    <g v-else-if="art === 'pommes'">
      <path d="M15 37 6 13l8-3 9 21-4-25 8-1 5 24 6-25 8 2-4 21 9-15 7 4-9 23Z" fill="#ffc738"/>
      <path d="M23 39 16 19l8-3 6 18 2-20h8l-1 23" fill="#ffdf77"/>
      <path d="M8 25q24 15 48 0l-7 33H15Z" fill="#f35136"/>
      <circle cx="32" cy="45" r="7" fill="#ffdf77" stroke="none"/>
    </g>
    <g v-else-if="art === 'leberkaes-semmel'">
      <rect x="8" y="35" width="48" height="18" rx="9" fill="#efa445"/>
      <path d="m5 31 54-3-3 14-50 2Z" fill="#b85538"/>
      <path d="m8 34 47-2-2 7-44 2Z" fill="#ffa08a" stroke="none"/>
      <path d="M5 31C4 3 58 2 59 29Z" fill="#ffca65"/>
      <path d="M17 16q17 12 28-2m-13 7v7" stroke="#fff0b0" stroke-width="4"/>
    </g>
    <g v-else-if="art === 'ayran'" stroke="#204477">
      <path d="m13 14 6 42q13 5 26 0l6-42Z" fill="white"/>
      <path d="m14 21 2 19q21-7 30 9l4-28q-18 9-36 0" fill="#3989da"/>
      <rect x="9" y="9" width="46" height="7" rx="3" fill="#96cef7"/>
      <path d="M32 27q-11 13 0 13t0-13" fill="white" stroke="none"/>
    </g>
    <g v-else-if="['mineralwasser', 'almdudler', 'cola'].includes(art)" transform="rotate(12 32 32)" stroke="#223f54">
      <path d="M26 9h12v8c0 5 9 6 9 14v23q0 6-6 6H23q-6 0-6-6V31c0-8 9-9 9-14Z"
        :fill="art === 'mineralwasser' ? '#94daf8' : art === 'cola' ? '#6d341f' : '#eea62e'"/>
      <rect x="24" y="3" width="16" height="7" rx="2" :fill="art === 'mineralwasser' ? '#2184d6' : '#ef4532'"/>
      <path d="M23 32q0-5 5-8m-5 25v5" stroke="white" opacity=".7" stroke-width="3"/>
      <path d="M17 32q15 4 30 0v15q-15 4-30 0Z" :fill="art === 'mineralwasser' ? '#238dde' : '#e73329'"/>
      <path v-if="art === 'almdudler'" d="m22 44 6-7 4 4 4-6 6 9Z" fill="#fff5b1" stroke="none"/>
      <path v-else d="M22 42q4-5 10-2t10-2" stroke="white" stroke-width="3"/>
    </g>
    <g v-else-if="art === 'apfelsaft-gespritzt'">
      <path d="m10 12 6 43q12 6 24 0l6-43Z" fill="#fff5d6"/>
      <path d="m14 24 4 29q10 5 20 0l4-29Z" fill="#ffb71e" stroke="none"/>
      <path d="m22 43-3-22m12 11 1-1m-4 8 1-1" stroke="white" stroke-width="3"/>
      <path d="M42 37C20 29 31 65 43 57 57 65 66 29 42 37Z" fill="#f35535"/>
      <path d="M43 38q-1-11 10-10 0 7-10 10Z" fill="#82c552"/>
    </g>
    <g v-else-if="art === 'radler'">
      <path d="M42 23h10q6 0 6 6v11q0 8-15 8v-6q9 0 9-5v-8H42Z" fill="#fffcf0"/>
      <rect x="9" y="16" width="37" height="42" rx="6" fill="#fffbda"/>
      <path d="M12 19h31v34H12Z" fill="#ffbf27" stroke="none"/>
      <path d="M19 48V31m9 17V31m9 17V31" stroke="#fff0af" stroke-width="4"/>
      <path d="M9 22Q1 9 15 10q9-13 18-2 18-1 13 14-8 5-14 0-8 5-13 0v7q-5 6-6-1v-6Z" fill="#fffdec"/>
    </g>
    <g v-else-if="art === 'kornspitz'" transform="rotate(-37 32 32)">
      <path d="M3 32C3 10 60 10 61 32 60 54 3 54 3 32Z" fill="#ce803a"/>
      <path d="m16 24 6 10m5-13 6 10m6-10 6 10" stroke="#ffda8b" stroke-width="4"/>
      <path d="m13 36 2 1m12 1-2 2m12-4 3 2m7-2 2 1m3-9 2 1" stroke="#ffecc6"/>
    </g>
    <g v-else-if="art === 'apfelstrudel'">
      <path d="m5 28 24-16q32-4 30 23L35 53H5Z" fill="#eb9736"/>
      <path d="M5 30q13-19 30 0v23H5Z" fill="#ffdc83"/>
      <path d="M11 45v-8q6-15 18-2v10Z" fill="#ffffcd"/>
      <path d="m19 34 2 2m-6 4 1 1m9-1 1 1" stroke-width="3"/>
      <path d="m14 23 16-9q15-1 21 6L34 31q-9-9-20-8Z" fill="white" stroke="none"/>
      <path d="m26 20 4 1m7-3 4 1m-8 5 4 1" stroke="#f7be60"/>
    </g>
    <g v-else-if="art === 'erdaepfelsalat'">
      <path d="M8 33Q4 19 18 20 20 7 33 15q13-8 15 6 12 0 8 12Z" fill="#ffcf4f"/>
      <path d="M18 29q-3-12 10-7l4 9m2-2q3-13 11-5l3 6" fill="#fff5a2"/>
      <path d="m14 24-3-5m15 2 1-6m10 9 5-4m6 8 4-2" stroke="#468539" stroke-width="4"/>
      <path d="M4 30q28 4 56 0-3 19-21 24H25Q7 49 4 30Z" fill="#fffef2"/>
      <path d="M8 39q24 5 48 0" stroke="#4aa88b" stroke-width="4"/>
    </g>
    <g v-else-if="art === 'kaffee'" stroke="#5b3420">
      <path d="M44 26h5q8 0 8 8t-8 8h-4" fill="none" stroke-width="4"/>
      <path d="M9 22h38l-4 27q-1 7-8 7H21q-7 0-8-7Z" fill="#fffaf0"/>
      <path d="M11 30h34l-2 13H13Z" fill="#a8643a" stroke="none"/>
      <path d="M22 16q-4-5 0-9m8 9q-4-5 0-9m8 9q-4-5 0-9" stroke="#c9a58b" stroke-width="3"/>
      <path d="M5 58h46" stroke-width="3"/>
    </g>
    <g v-else class="monogram">
      <circle cx="32" cy="32" r="26" stroke-width="3"/>
      <circle cx="32" cy="32" r="19" stroke-width="1.5" stroke-dasharray="2 4"/>
      <text x="32" y="33" text-anchor="middle" dominant-baseline="central">{{ initial }}</text>
    </g>
  </svg>
</template>

<style scoped>
.monogram circle { fill: #ffffffb3; stroke: var(--accent, #74381f); }
.monogram text {
  fill: var(--accent, #74381f);
  stroke: none;
  font: 800 25px 'DM Sans Variable', system-ui, sans-serif;
}
</style>
