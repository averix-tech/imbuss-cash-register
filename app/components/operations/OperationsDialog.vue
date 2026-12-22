<script setup lang="ts">
import TimePanel from '../staff/TimePanel.vue'
import CurrencySettings from './CurrencySettings.vue'
import PrintSettings from '../receipts/PrintSettings.vue'
import StaffPanel from '../staff/StaffPanel.vue'
import { useStaff } from '../staff/staff'
import RecoveryPanel from '../recovery/RecoveryPanel.vue'
import FiscalPanel from '../fiscal/FiscalPanel.vue'
import ReceiptDialog from '../receipts/ReceiptDialog.vue'
import { buildReceipt, type ReceiptBusiness, type FiscalReceipt as PrintReceipt } from '../receipts/receipt'
import type { RegisterStorage, SaleRecord } from '../register/types'
import SpecialReceiptDialog from '../receipts/SpecialReceiptDialog.vue'
import type { FiscalReceipt } from '../fiscal/types'
import type { OpenDraft } from '../recovery/types'
import { Users, Keyboard, CreditCard, Printer, ListChecks, HardDriveDownload, ShieldCheck, ArrowLeftRight, Building2, ClipboardList, Store, Wallet, X } from '@lucide/vue'
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import DailyReportPanel from './DailyReportPanel.vue'
import MovementPanel from './MovementPanel.vue'
import { createRequestId, formatEuro } from '../../domain/register'
import { MOVEMENT_LABELS, ref as reference } from './operations'
import ShiftPanel from './ShiftPanel.vue'
import type { Settings, OperationsStorage, OperationsTab, ReportReceipt } from './types'
import { errorText, useOperations } from './useOperations'

const props = defineProps<{
  settings?: Settings
  storage: OperationsStorage
  hasDevices?: boolean
  hasTerminal?: boolean
  initialTab?: OperationsTab
  getReceipt?: RegisterStorage['getReceipt']
  printReport?: (rows: import('../receipts/receipt').PrintRow[]) => Promise<boolean>
  directCopy?: (sale: SaleRecord & { business: ReceiptBusiness }) => Promise<boolean>
  draftOpen?: boolean
  /** Bestellung, die in einer externen Sicherung fehlen würde. */
  openDraft?: OpenDraft | null
}>()

const emit = defineEmits<{
  close: []
  settings: [settings: Settings]
  changed: []
  restored: []
  setup: []
  devices: []
  terminal: []
  completed: [step: 'business' | 'shift']
  shiftState: [open: boolean]
}>()

const staff = useStaff()
const manager = computed(() => staff?.manager.value ?? true)
const ops = useOperations(props.storage, () => emit('changed'), undefined, () => staff?.operator.value?.id)
const { shift, busy, error, notice, report, shiftLoaded, shiftError, historyError, recovery } = ops

watch([shift, ops.shiftLoaded], ([current, loaded]) => {
  if (loaded) emit('shiftState', !!current)
})

watch(ops.lastClosed, closed => {
  if (closed && closed.totals.cashSalesCents > 0) emit('completed', 'shift')
})

const TABS: Array<{ id: OperationsTab, label: string, icon: typeof Wallet }> = [
  { id: 'shift', label: 'Schicht', icon: Wallet },
  { id: 'movement', label: 'Kassenbewegung', icon: ArrowLeftRight },
  { id: 'report', label: 'Tagesbericht', icon: ClipboardList },
]

if (props.storage.business && props.storage.saveBusiness) {
  TABS.push({ id: 'business', label: 'Belegkopf', icon: Building2 })
}

if (props.storage.fiscal) TABS.push({ id: 'fiscal', label: 'RKSV', icon: ShieldCheck })
if (props.storage.recovery) TABS.push({ id: 'backup', label: 'Datensicherung', icon: HardDriveDownload })
if (props.storage.settings) TABS.push({ id: 'settings', label: 'Einstellungen', icon: Keyboard })

if (props.storage.staff) TABS.push({ id: 'staff', label: 'Mitarbeiter', icon: Users })

const keyboardModes = { auto: 'Automatisch', always: 'Immer', off: 'Aus' }
async function saveSettings(next: Settings) {
  if (!props.storage.settings || locked.value) return
  busy.value = true
  error.value = ''
  notice.value = undefined
  try {
    await props.storage.settings.save(createRequestId(), next)
    emit('settings', next)
    emit('changed')
    notice.value = { tone: 'success', text: 'Einstellungen gespeichert.' }
  } catch (cause) {
    error.value = errorText(cause, 'Einstellungen konnten nicht gespeichert werden.')
  } finally {
    busy.value = false
  }
}

const recoveryBusy = ref(false)
const fiscalBusy = ref(false)
const printing = ref(false)
const special = ref<PrintReceipt>()
const copy = ref<SaleRecord & { business: ReceiptBusiness }>()
const previewOpen = computed(() => !!special.value || !!copy.value)
/** Element, das die Vorschau geöffnet hat; erhält danach wieder den Fokus. */
let opener: HTMLElement | null = null
function closePreview() {
  copy.value = undefined
  special.value = undefined
  const target = opener
  opener = null
  void nextTick(() => {
    const next = target?.isConnected && !target.closest('[inert]') && !(target as HTMLButtonElement).disabled ? target : dialog.value
    next?.focus()
  })
}
// Aus dem Bericht ausschließlich die gespeicherte Kopie mit ihrem damaligen
// Belegkopf laden. Kein Aufruf des Zahlungs- oder Stornowegs.
async function openCopy(row: ReportReceipt) {
  if (!props.getReceipt || locked.value || tab.value !== 'report' || !report.value?.receipts.includes(row)) return
  opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
  busy.value = true
  notice.value = undefined
  error.value = ''
  try {
    const sale = await props.getReceipt(row.saleId)
    const receipt = buildReceipt(sale, 'copy')
    if (!sale.business || sale.saleId !== row.saleId || sale.createdAt !== row.createdAt || sale.isReversal !== row.isReversal
      || receipt.reversalOfSaleId !== row.reversalOfSaleId || receipt.totalCents !== row.totalCents
      || receipt.cashCents !== row.cashCents || receipt.cardCents !== row.cardCents
      || receipt.tipCents !== row.tipCents) {
      throw new Error('Beleg weicht vom Tagesbericht ab. Bitte Bericht aktualisieren und Journal prüfen.')
    }
    if (await props.directCopy?.(sale)) {
      notice.value = { tone: 'info', text: 'Kopie gesendet. Ausdruck prüfen.' }
      return
    }
    copy.value = sale
  } catch (cause) {
    error.value = errorText(cause, 'Beleg konnte nicht geöffnet werden. Bitte erneut versuchen.')
    opener = null
  } finally {
    busy.value = false
  }
}

async function printSpecial(receipt: FiscalReceipt) {
  if (!props.storage.business || printing.value || special.value) return
  opener = document.activeElement instanceof HTMLElement && document.activeElement !== document.body ? document.activeElement : null
  printing.value = true
  try {
    profile.value = await props.storage.business()
    const { kind, receiptNumber, createdAt, qrPayload, signatureFailed } = receipt
    if (kind === 'normal' || kind === 'cancellation') throw new Error('Verkaufsbeleg bitte im Verlauf öffnen.')
    special.value = { kind: kind === 'collective' ? 'recovery' : kind, receiptId: receiptNumber,
      period: receipt.period, replaces: receipt.replaces, registerId: profile.value.registerId, issuedAt: createdAt, qrPayload, signatureFailed }
  } catch (cause) {
    error.value = errorText(cause, 'Sonderbeleg konnte nicht geöffnet werden.')
  } finally {
    printing.value = false
  }
}

const profile = ref({ name: '', address: '', registerId: '' })
const loaded = ref(false)
const profileLocked = ref(false)
async function loadProfile() {
  if (!props.storage.business || loaded.value) return
  busy.value = true
  try {
    profile.value = await props.storage.business()
    profileLocked.value = !!(await props.storage.fiscal?.status())?.startReceipt
    loaded.value = true
  } catch (cause) {
    error.value = errorText(cause, 'Belegkopf konnte nicht geladen werden.')
  } finally {
    busy.value = false
  }
}

async function saveProfile() {
  if (!props.storage.saveBusiness || busy.value || !loaded.value) return
  busy.value = true
  error.value = ''
  notice.value = undefined
  try {
    await props.storage.saveBusiness(profile.value)
    emit('completed', 'business')
    notice.value = { tone: 'success', text: 'Belegkopf für neue Belege gespeichert.' }
    emit('changed')
  } catch (cause) {
    error.value = errorText(cause, 'Belegkopf konnte nicht gespeichert werden.')
  } finally {
    busy.value = false
  }
}

const dialog = ref<HTMLElement>()
const tab = ref<OperationsTab>(props.initialTab ?? 'shift')
const locked = computed(() => busy.value || recoveryBusy.value || fiscalBusy.value || printing.value || previewOpen.value)

function select(next: OperationsTab): void {
  if (locked.value || tab.value === next) return
  notice.value = undefined
  error.value = ''
  tab.value = next
  if (next === 'business') void loadProfile()
}

function onTabKeydown(event: KeyboardEvent): void {
  const index = TABS.findIndex(entry => entry.id === tab.value)
  const offset = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0
  if (offset === 0) return
  const next = (index + offset + TABS.length) % TABS.length
  event.preventDefault()
  select(TABS[next]!.id)
  nextTick(() => dialog.value?.querySelector<HTMLElement>(`#ops-tab-${tab.value}`)?.focus())
}

function close(): void {
  if (locked.value) return
  emit('close')
}

function onKeydown(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  event.stopPropagation()
  close()
}

// Ein Bericht wird erst geladen, wenn der Bereich geöffnet wird.
watch(tab, (next) => {
  if (next === 'report') void ops.reloadReport()
  nextTick(() => dialog.value?.querySelector('.ops-body')?.scrollTo?.(0, 0))
}, { immediate: true })

// Nach Buchungen ist ein bereits geladener Bericht veraltet.
watch(() => [shift.value, ops.lastClosed.value], () => {
  if (report.value && tab.value !== 'report') report.value = null
})

onMounted(() => {
  window.addEventListener('keydown', onKeydown)
  void ops.init().then(() => {
    if (tab.value === 'business') void loadProfile()
  })
  nextTick(() => dialog.value?.focus())
})

onUnmounted(() => {
  window.removeEventListener('keydown', onKeydown)
})
</script>

<template>
  <!-- Während der Belegvorschau ist der Dialog dahinter nicht bedienbar. -->
  <div class="ops-backdrop" :inert="previewOpen ? true : undefined" :aria-hidden="previewOpen ? 'true' : undefined">
    <section
      ref="dialog"
      class="ops-dialog"
      role="dialog"
      aria-modal="true"
      aria-labelledby="ops-title"
      :aria-busy="busy"
      tabindex="-1"
    >
      <header class="ops-head">
        <div class="ops-title">
          <Store :size="22" aria-hidden="true" />
          <div>
            <p class="eyebrow">Kassenbetrieb</p>
            <h2 id="ops-title">Schicht &amp; Tagesabschluss</h2>
          </div>
        </div>
        <p v-if="!shiftLoaded" class="shift-state shift-state--closed">{{ shiftError ? 'Schichtstatus unbekannt' : 'Schicht wird geprüft …' }}</p>
        <p v-else class="shift-state" :class="shift ? 'shift-state--open' : 'shift-state--closed'" aria-live="polite">
          {{ shift ? `Schicht ${reference.shift(shift.shiftId)} offen` : 'Keine Schicht offen' }}
        </p>
        <button type="button" class="ui-button ui-secondary icon-button" :disabled="locked" aria-label="Dialog schließen" @click="close">
          <X :size="22" />
        </button>
      </header>

      <nav class="ops-tabs" role="tablist" aria-label="Bereiche" @keydown="onTabKeydown">
        <button
          v-for="entry in TABS"
          :id="`ops-tab-${entry.id}`"
          :key="entry.id"
          type="button"
          role="tab"
          class="ops-tab"
          :class="`ops-tab--${entry.id}`"
          :aria-selected="tab === entry.id"
          :aria-controls="`ops-panel-${entry.id}`"
          :tabindex="tab === entry.id ? 0 : -1"
          :disabled="locked && tab !== entry.id"
          @click="select(entry.id)"
        >
          <component :is="entry.icon" :size="19" aria-hidden="true" /> {{ entry.label }}
        </button>
      </nav>

      <p v-if="error" class="banner banner--error ops-error" role="alert">{{ error }}</p>
      <p v-if="notice" class="banner ops-notice" :class="`banner--${notice.tone}`" role="status">{{ notice.text }}</p>

      <div
        :id="`ops-panel-${tab}`"
        class="ops-body"
        role="tabpanel"
        :aria-labelledby="`ops-tab-${tab}`"
      >
        <div v-if="(tab === 'shift' || tab === 'movement') && shiftError" class="card">
          <p class="banner banner--error" role="alert">{{ shiftError }}</p>
          <button type="button" class="ui-button ui-secondary secondary-button retry-shift" :disabled="busy" @click="ops.init">Erneut prüfen</button>
        </div>
        <div v-else-if="(tab === 'shift' || tab === 'movement') && recovery" class="card movement-recovery">
          <h3>{{ recovery.booked ? 'Bereits gebucht – nicht wiederholen' : 'Vorgemerkte Bewegung noch nicht gebucht' }}</h3>
          <p>{{ MOVEMENT_LABELS[recovery.request.kind] }} · {{ formatEuro(recovery.request.amountCents) }} · {{ recovery.request.reason }}</p>
          <button v-if="!recovery.booked" class="ui-button ui-primary primary-button retry-movement" :disabled="busy" @click="ops.resolveMovement(true)">Mit derselben Buchungs-ID erneut buchen</button>
          <button class="ui-button ui-secondary secondary-button acknowledge" :disabled="busy" @click="ops.resolveMovement(false)">
            {{ recovery.booked ? 'Buchung zur Kenntnis genommen' : 'Vormerkung verwerfen' }}
          </button>
        </div>
        <div v-if="tab === 'shift' && historyError" class="card">
          <p role="alert">{{ historyError }}</p>
          <button class="ui-button ui-secondary secondary-button retry-history" :disabled="busy" @click="ops.init">Abschlüsse erneut laden</button>
        </div>
        <!-- KeepAlive: Eingaben bleiben beim Wechsel der Bereiche erhalten. -->
        <StaffPanel v-if="tab === 'staff'" @busy="busy = $event" @changed="emit('changed')" />
        <TimePanel v-if="tab === 'staff' && staff?.api?.time && staff.operator.value" :storage="storage"
          @busy="busy = $event" @changed="emit('changed')" />
        <p v-if="!manager && (tab === 'settings' || tab === 'business')">Bitte zuerst eine Leitung anmelden.</p>
        <section v-if="tab === 'settings' && manager" class="card">
          <h3>Bildschirmtastatur</h3>
          <p>Automatisch öffnet die Tastatur bei Eingabe mit Finger oder Stift.</p>
          <div class="keyboard-modes">
            <button v-for="(label, key) in keyboardModes" :key="key" type="button" class="ui-button ui-secondary ui-choice secondary-button"
              :aria-pressed="(settings?.keyboard ?? 'auto') === key" :disabled="locked" @click="saveSettings({ ...settings, keyboard: key })">{{ label }}</button>
          </div>
        </section>
        <CurrencySettings v-if="tab === 'settings' && manager && settings" :settings="settings" :busy="locked" @save="saveSettings" />
        <PrintSettings v-if="tab === 'settings' && manager && settings" :settings="settings" :busy="locked" @save="saveSettings" />
        <form v-if="tab === 'business' && manager" class="card profile" @submit.prevent="saveProfile">
          <h3>Betriebsdaten für neue Belege</h3>
          <p v-if="profileLocked" class="muted">Der Belegkopf ist seit dem RKSV-Startbeleg festgeschrieben.</p>
          <p v-else class="muted">Bereits gebuchte Belege behalten ihren bisherigen Belegkopf.</p>
          <label class="field">Betriebsname<input class="ui-field" v-model.trim="profile.name" required maxlength="80" :disabled="profileLocked || busy || !loaded"></label>
          <label class="field">Anschrift<input class="ui-field" v-model.trim="profile.address" required maxlength="160" :disabled="profileLocked || busy || !loaded"></label>
          <label class="field">Kassennummer<input class="ui-field" v-model.trim="profile.registerId" required :maxlength="profileLocked ? 40 : 30" :disabled="profileLocked || busy || !loaded"></label>
          <button type="submit" class="ui-button ui-primary primary-button" :disabled="profileLocked || busy || !loaded">Belegkopf speichern</button>
        </form>
        <RecoveryPanel v-if="tab === 'backup' && storage.recovery" :storage="storage.recovery" :draft-open="draftOpen" :open-draft="openDraft"
          @busy="recoveryBusy = $event" @restored="emit('restored')" />
        <FiscalPanel v-if="tab === 'fiscal' && storage.fiscal" :storage="storage.fiscal"
          @busy="fiscalBusy = $event" @print="printSpecial" @changed="loaded = false; emit('changed')" />
        <KeepAlive v-if="!(shiftError || recovery) || tab === 'report' || tab === 'business'">
          <ShiftPanel v-if="tab === 'shift'" :ops="ops" @movement="select('movement')" />
          <MovementPanel v-else-if="tab === 'movement'" :ops="ops" @open-shift="select('shift')" />
          <DailyReportPanel v-else-if="tab === 'report'" :ops="ops" :print-report="printReport" :can-read-receipts="!!getReceipt" @copy="openCopy" />
        </KeepAlive>
      </div>

      <footer class="ops-actions">
        <button v-if="hasTerminal && manager" type="button" class="ui-button ui-secondary secondary-button open-terminal" :disabled="locked" @click="emit('terminal')"><CreditCard :size="20" /> Kartenterminal</button>
        <template v-if="hasDevices && manager">
          <button type="button" class="ui-button ui-secondary secondary-button open-guide" :disabled="locked" @click="emit('setup')"><ListChecks :size="20" /> Ersteinrichtung</button>
          <button type="button" class="ui-button ui-secondary secondary-button open-devices" :disabled="locked" @click="emit('devices')"><Printer :size="20" /> Geräte</button>
        </template>
        <button type="button" class="ui-button ui-secondary secondary-button" :disabled="locked" @click="close">Schließen</button>
      </footer>
    </section>
  </div>
  <ReceiptDialog v-if="copy" :sale="copy" :business="copy.business" mode="copy" @close="closePreview" />
  <SpecialReceiptDialog v-if="special" :business="profile" :fiscal="special" @close="closePreview" />
</template>

<style scoped src="./operations.css"></style>
