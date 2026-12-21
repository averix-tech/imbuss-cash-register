import { invoke } from '@tauri-apps/api/core'
import type { CardPinStatus, FiscalStorage } from './types'

function send<T>(action: string, data: object = {}): Promise<T> {
  return invoke<T>('fiscal', { request: { action, ...data } })
}

export const fiscal: FiscalStorage = {
  status: () => send('status'),
  closeRegister: (requestId, confirmRegisterId) => send('receipt', { requestId, kind: 'closing', confirmRegisterId }),
  replaceAnnual: (requestId, replaces) => send('receipt', { requestId, kind: 'annual', replaces }),
  findSpecial: number => send('findSpecial', { number }),
  configure: input => send('configure', { input }),
  checkSigner: () => send('checkSigner'),
  // Eigener Befehl statt `fiscal`: Die PIN darf nie im Fiskaljournal landen.
  saveCardPin: pin => invoke<CardPinStatus>('save_card_pin', { pin }),
  createStartReceipt: requestId => send('receipt', { requestId, kind: 'start' }),
  confirmRegistration: input => send('register', { input }),
  recordStartVerification: input => send('verify', { input }),
  createSpecialReceipt: (requestId, kind) => send('receipt', { requestId, kind }),
  exportDep: () => send('export'),
  beginOutage: (requestId, reason) => send('outage', { requestId, reason }),
  recoverSigner: requestId => send('receipt', { requestId, kind: 'collective' }),
  revealAesKey: () => send('reveal'),
}
