import { computed, ref } from 'vue'
import type { DeviceConfig, DeviceStorage } from '../devices/types'

// Nur Bedienhilfe im lokalen WebView-Profil. Der Fiskalstatus kommt immer aus der Kasse.
const key = 'imbuss.setup.v1'
type Step = 'business' | 'catalog' | 'shift' | 'devices'
function read() {
  try {
    const data = JSON.parse(localStorage.getItem(key) ?? 'null')
    if (data && typeof data === 'object' && !Array.isArray(data)) return data as Record<string, unknown>
  } catch { /* Auch bei deaktiviertem Webspeicher bleibt die Kasse bedienbar. */ }
  return {}
}

export function useSetup(storage?: DeviceStorage) {
  const state = ref(read())
  const showWelcome = !!storage && state.value.seen !== true
  const config = ref<DeviceConfig>()
  const fiscalReady = ref(false)
  const tested = computed(() => !!config.value?.printer && state.value.devices === JSON.stringify(
    [config.value.printer, config.value.drawerEnabled],
  ))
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
  async function loadDevices() {
    try { config.value = await storage?.getDeviceConfig() } catch { config.value = undefined }
  }
  return { showWelcome, completed, mark, fiscalReady, config, tested, loadDevices }
}
