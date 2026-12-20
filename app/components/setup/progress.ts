import { computed, ref } from 'vue'
import { DEVICE_TIMEOUTS, DEVICE_TIMEOUT_TEXT, withTimeout, type DeviceConfig, type DeviceStorage } from '../devices/types'

// Nur Bedienhilfe im lokalen WebView-Profil. Der Fiskalstatus kommt immer aus der Kasse.
const key = 'imbuss.setup.v1'
type Step = 'business' | 'catalog' | 'shift' | 'queue'
function read() {
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? 'null')
    if (data && typeof data === 'object' && !Array.isArray(data)) return data as Record<string, unknown>
  } catch { /* Auch bei deaktiviertem Webspeicher bleibt die Kasse bedienbar. */ }
  return {}
}

export function useSetup(storage?: DeviceStorage) {
  const state = ref<Record<string, unknown>>(storage ? read() : {})
  const showWelcome = !!storage && state.value.seen !== true
  const config = ref<DeviceConfig>()
  const fiscalReady = ref(false)
  const queue = computed(() => state.value.queue === 'print' || state.value.queue === 'drawer' ? state.value.queue : '')
  const confirmed = ref(false)
  const tested = computed(() => !!config.value?.printer && confirmed.value && !queue.value)
  const completed = computed(() => {
    const steps = ['business', 'catalog', 'shift'].filter(id => state.value[id] === true)
    if (tested.value) steps.push('devices')
    if (fiscalReady.value) steps.push('fiscal')
    return steps
  })

  function mark(step: Step | 'seen', value: boolean | string = true) {
    if (!storage) return
    state.value[step] = value
    try { localStorage.setItem(key, JSON.stringify(state.value)) } catch { /* Fortschritt bleibt für diese Sitzung. */ }
  }
  // Eine verspätete Startantwort darf keinen späteren Widerruf aufheben.
  let generation = 0
  function selectDevice(next: DeviceConfig, passed = false) {
    generation++
    config.value = next
    confirmed.value = passed
  }
  async function loadDevices() {
    if (!storage) return
    const token = ++generation
    try {
      const [current, passed] = await withTimeout(
        Promise.all([storage.getDeviceConfig(), storage.getDeviceTested()]),
        DEVICE_TIMEOUTS.list, DEVICE_TIMEOUT_TEXT.list,
      )
      if (token === generation) selectDevice(current, passed === true && !queue.value)
    } catch {
      if (token === generation) confirmed.value = false
    }
  }
  return { showWelcome, completed, mark, fiscalReady, config, confirmed, tested, loadDevices, selectDevice, queue }
}
