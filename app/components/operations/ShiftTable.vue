<script setup lang="ts">
import { formatEuro } from '../../domain/register'
import { differenceKind, formatSignedEuro, formatViennaDateTime, ref as reference } from './operations'
import type { Shift } from './types'

defineProps<{ shifts: readonly Shift[] }>()
</script>

<template>
  <div class="table-wrap">
    <table class="data-table history-table">
      <thead>
        <tr>
          <th scope="col">Schicht</th>
          <th scope="col">Eröffnet</th>
          <th scope="col">Abgeschlossen</th>
          <th scope="col" class="num">Anfang</th>
          <th scope="col" class="num">Soll</th>
          <th scope="col" class="num">Ist</th>
          <th scope="col" class="num">Differenz</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="entry in shifts" :key="entry.shiftId" :data-shift-id="entry.shiftId">
          <th scope="row">{{ reference.shift(entry.shiftId) }}
            <template v-if="entry.drawer?.total"><br><small>Lade {{ entry.drawer.total }} · mit Beleg {{ entry.drawer.withSale }} · ohne Beleg {{ entry.drawer.manual }}</small></template>
            <template v-if="entry.openCardRefundCount"><br><small class="neg">Karte offen {{ formatEuro(entry.openCardRefundCents) }}</small></template>
            <template v-if="entry.totals.tipCents"><br><small>Trinkgeld {{ formatSignedEuro(entry.totals.tipCents) }}</small></template>
          </th>
          <td>{{ formatViennaDateTime(entry.openedAt) }}<div>{{ entry.openedByName }}</div></td>
          <td>{{ entry.closedAt ? formatViennaDateTime(entry.closedAt) : 'offen' }}<div>{{ entry.closedByName }}</div></td>
          <td class="num">{{ formatEuro(entry.openingCents) }}</td>
          <td class="num">{{ formatEuro(entry.expectedCents ?? entry.totals.expectedCents) }}</td>
          <td class="num">{{ entry.countedCents === null ? '–' : formatEuro(entry.countedCents) }}</td>
          <td
            class="num diff-cell"
            :class="entry.differenceCents === null ? '' : `difference--${differenceKind(entry.differenceCents)}`"
          >
            {{ entry.differenceCents === null ? '–' : formatSignedEuro(entry.differenceCents) }}
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped src="./operations.css"></style>
