import { invoke } from '@tauri-apps/api/core'
import type { TerminalConfig, TerminalState } from './types'

export const terminal = {
  config: () => invoke<TerminalConfig>('payment_config'),
  pair: (config: TerminalConfig, code: string, location: string) =>
    invoke<string>('payment_pair', { config, code, location }),
  test: (config: TerminalConfig) => invoke<string>('payment_test', { config }),
  configure: (config: TerminalConfig) => invoke<void>('payment_configure', { config }),
  charge: (requestId: string, action: 'status' | 'start' | 'poll' | 'cancel') =>
    invoke<TerminalState>('payment_terminal', { requestId, action }),
  reconcile: (requestId: string, evidence: string, paid: boolean) =>
    invoke<TerminalState>('payment_reconcile', { requestId, evidence, paid }),
  refund: (reversalSaleId: number, action: 'status' | 'refund' | 'pollRefund') =>
    invoke<TerminalState>('payment_refund', { reversalSaleId, action }),
}

export type TerminalApi = typeof terminal
