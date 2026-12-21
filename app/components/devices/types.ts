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
  printReport?: (rows: import('../receipts/receipt').PrintRow[]) => Promise<boolean>
  printReceipt?: (saleId: number, mode: import('../receipts/receipt').ReceiptMode, rows: import('../receipts/receipt').PrintRow[]) => Promise<boolean>
  listPrinters(): Promise<string[]>
  getDeviceConfig(): Promise<DeviceConfig>
  saveDeviceConfig(config: DeviceConfig): Promise<void>
  testPrinter(): Promise<void>
  getDeviceTested(): Promise<boolean>
  setDeviceTested(config: DeviceConfig, tested: boolean): Promise<void>
  openDrawer(test?: boolean, opening?: { requestId: string, saleId?: number, employeeId?: string }): Promise<void>
}

/** Ergebnis eines vom Personal ausdrücklich bestätigten Gerätetests. */
export type DeviceTestResult = {
  printer: string
  /** confirmed = Öffnung bestätigt, none = keine Kassenlade eingerichtet. */
  drawer: 'confirmed' | 'none'
}

/** Präfix der Geräteanbindung: Auftrag evtl. noch in der Windows-Warteschlange. */
export const QUEUE_UNCLEAR_PREFIX = 'WARTESCHLANGE_UNKLAR:'

/**
 * Höchste Wartezeit je Geräteanfrage in Millisekunden. Das Backend wartet beim
 * Testbon bis 20 s und bei der Lade bis 8 s auf die Übernahme, dazu kommen
 * Prüfung und Übergabe an Windows.
 */
export const DEVICE_TIMEOUTS = {
  list: 15_000,
  save: 15_000,
  print: 35_000,
  drawer: 20_000,
} as const

/** Meldungen bei ausbleibender Antwort. Druck und Lade gelten dann als unklar. */
export const DEVICE_TIMEOUT_TEXT = {
  list: 'Die Geräteanbindung antwortet nicht. Bitte erneut versuchen.',
  save: 'Die Geräteanbindung antwortet nicht. Ob gespeichert wurde, ist unklar. Liste aktualisieren und prüfen.',
  print: 'Keine Antwort vom Bondrucker. Ob der Testbon noch gedruckt wird, ist unklar.',
  drawer: 'Keine Antwort von der Kassenlade. Ob der Öffnungsimpuls noch ausgeführt wird, ist unklar.',
} as const

/** Keine Antwort binnen der Wartezeit: Ausgang des Auftrags ist unklar. */
export class DeviceTimeoutError extends Error {
  constructor(message: string) {
    super(message)
    this.name = 'DeviceTimeoutError'
  }
}

/**
 * Beendet das Warten auf eine Geräteanfrage nach `ms`. Die Anfrage selbst wird
 * dabei weder abgebrochen noch wiederholt. Eine spätere Antwort verfällt.
 */
export function withTimeout<T>(request: Promise<T>, ms: number, message: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new DeviceTimeoutError(message)), ms)
  })
  return Promise.race([request, timeout]).finally(() => clearTimeout(timer))
}

function rawText(error: unknown): string {
  return typeof error === 'string' ? error : error instanceof Error ? error.message : ''
}

/**
 * Unklarer Auftrag: Zeitüberschreitung oder vom Backend gemeldeter, nicht
 * löschbarer Auftrag. Darf nie automatisch wiederholt werden.
 */
export function isQueueUnclear(error: unknown): boolean {
  if (error instanceof DeviceTimeoutError) return true
  return rawText(error).trimStart().startsWith(QUEUE_UNCLEAR_PREFIX)
}

/** Fehlermeldung ohne internes Präfix, für die Anzeige. */
export function deviceErrorText(error: unknown): string {
  const text = rawText(error).trimStart()
  return text.startsWith(QUEUE_UNCLEAR_PREFIX) ? text.slice(QUEUE_UNCLEAR_PREFIX.length).trimStart() : text
}
