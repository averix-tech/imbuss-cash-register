import type { CashMovement } from './types'

export type MovementRequest = Omit<CashMovement, 'movementId' | 'createdAt'>
export type MovementJournal = {
  read(): Promise<MovementRequest | null>
  prepare(request: MovementRequest): Promise<void>
  acknowledge(requestId: string, booked: boolean): Promise<void>
}

// In-Memory-Adapter behalten die Vormerkung so lange wie ihren Speicher.
// Der Desktop-Adapter liefert immer das persistente SQLite-Journal.
const pending = new WeakMap<object, MovementRequest>()
export function inMemoryJournal(storage: object): MovementJournal {
  return {
    async read() { return pending.get(storage) ?? null },
    async prepare(request) {
      const current = pending.get(storage)
      if (current && current.requestId !== request.requestId) throw new Error('Zuerst die vorgemerkte Bewegung prüfen.')
      pending.set(storage, request)
    },
    async acknowledge(id) {
      if (pending.get(storage)?.requestId === id) pending.delete(storage)
    },
  }
}
