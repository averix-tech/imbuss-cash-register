import { invoke } from '@tauri-apps/api/core'
import type { DeviceStorage } from './types'

/** Tauri-Anbindung für Bondrucker und Kassenlade. */
export const devices: DeviceStorage = {
  listPrinters: () => invoke('list_printers'),
  getDeviceConfig: () => invoke('get_device_config'),
  saveDeviceConfig: config => invoke('save_device_config', { config }),
  testPrinter: () => invoke('test_printer'),
  openDrawer: () => invoke('open_drawer'),
}
