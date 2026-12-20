/** Gespeicherte Geräteeinstellung der Kasse. */
export type DeviceConfig = {
  /** Name des Bondruckers wie im Betriebssystem, null = keiner gewählt. */
  printer: string | null
  /** Kassenlade hängt am Bondrucker und wird über ihn geöffnet. */
  drawerEnabled: boolean
}

/**
 * Geräteanbindung. Keine Methode bucht etwas: Testbon und Ladentest sind
 * reine Geräteaktionen und dürfen beliebig oft wiederholt werden.
 */
export type DeviceStorage = {
  listPrinters(): Promise<string[]>
  getDeviceConfig(): Promise<DeviceConfig>
  saveDeviceConfig(config: DeviceConfig): Promise<void>
  testPrinter(): Promise<void>
  openDrawer(): Promise<void>
}

/** Ergebnis eines vom Personal ausdrücklich bestätigten Gerätetests. */
export type DeviceTestResult = {
  printer: string
  /** confirmed = Öffnung bestätigt, none = keine Kassenlade eingerichtet. */
  drawer: 'confirmed' | 'none'
}
