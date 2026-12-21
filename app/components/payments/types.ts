export const providerLabels = {
  manual: 'Manuell',
  sumup: 'SumUp',
  stripe: 'Stripe Terminal',
  worldline: 'Worldline',
  hobex: 'hobex',
}

export type Provider = keyof typeof providerLabels
export interface TerminalConfig {
  provider: Provider
  merchant: string
  terminal: string
  test: boolean
}

export interface TerminalState {
  provider: Provider
  status: 'manual' | 'new' | 'pending' | 'succeeded' | 'declined' | 'cancelled' | 'unknown' | 'refunded' | 'refunding' | 'refundFailed'
  reference: string
  message: string
  manualRefund?: boolean
}

export function isZvt(provider: Provider) {
  return provider === 'worldline' || provider === 'hobex'
}

export function automaticRefund(state?: TerminalState | null) {
  return !!state && state.provider !== 'manual' && !state.manualRefund && !isZvt(state.provider)
}
