import { createRequestId } from '../../domain/register'
import { invoke } from '@tauri-apps/api/core'
import { DEVICE_TIMEOUT_TEXT as TEXT, DEVICE_TIMEOUTS as MS, withTimeout, type DeviceConfig, type DeviceStorage } from './types'

/**
 * Tauri-Anbindung für Bondrucker und Kassenlade. Jede Anfrage hat eine feste
 * Wartezeit, damit die Kasse nie unbegrenzt beschäftigt bleibt. Nichts wird
 * automatisch wiederholt.
 */
export const devices: DeviceStorage = {
  printReport: rows => invoke('print_report', { rows }),
  printReceipt: (saleId, mode, rows) => invoke('print_receipt', { saleId, mode, rows }),
  listPrinters: () => withTimeout(invoke<string[]>('list_printers'), MS.list, TEXT.list),
  getDeviceConfig: () => withTimeout(invoke<DeviceConfig>('get_device_config'), MS.list, TEXT.list),
  saveDeviceConfig: config => withTimeout(invoke<void>('save_device_config', { config }), MS.save, TEXT.save),
  testPrinter: () => withTimeout(invoke<void>('test_printer'), MS.print, TEXT.print),
  getDeviceTested: () => withTimeout(invoke<boolean>('get_device_tested'), MS.list, TEXT.list),
  setDeviceTested: (config, tested) => withTimeout(invoke<void>('set_device_tested', { config, tested }), MS.save, TEXT.save),
  openDrawer: (test = false, opening) => withTimeout(invoke<void>('open_drawer',
    test ? { test } : { test, ...(opening ?? { requestId: createRequestId() }) }), MS.drawer, TEXT.drawer),
}
