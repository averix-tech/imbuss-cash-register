import { encode } from 'uqr'

/** Ruhezone in Modulen; ISO/IEC 18004 verlangt mindestens 4. */
export const QR_QUIET_ZONE = 4

export type QrMatrix = {
  /** Kantenlänge inklusive Ruhezone in Modulen. */
  size: number
  /** true = dunkles Modul. */
  modules: boolean[][]
  version: number
}

/**
 * Erzeugt die QR-Matrix lokal und ohne Netz aus genau dem übergebenen Text.
 * Der Text wird weder gekürzt noch normalisiert. Liefert null, wenn er sich
 * nicht kodieren lässt oder kein reines ASCII ist.
 */
export function fiscalQrMatrix(payload: string): QrMatrix | null {
  if (typeof payload !== 'string' || !payload || !/^[\x20-\x7e]+$/.test(payload)) return null
  try {
    const result = encode(payload, { ecc: 'M', border: QR_QUIET_ZONE })
    if (!result.size || result.data.length !== result.size) return null
    return { size: result.size, modules: result.data, version: result.version }
  } catch {
    return null
  }
}

/** SVG-Pfad aller dunklen Module, ein Quadrat je Modul. */
export function qrPath(matrix: QrMatrix): string {
  const parts: string[] = []
  matrix.modules.forEach((row, y) => row.forEach((dark, x) => {
    if (dark) parts.push(`M${x} ${y}h1v1h-1z`)
  }))
  return parts.join('')
}
