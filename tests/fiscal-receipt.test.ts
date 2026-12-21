// @vitest-environment jsdom
import { enableAutoUnmount, flushPromises, mount, type VueWrapper } from '@vue/test-utils'
import jsQR from 'jsqr'
import { afterEach, describe, expect, it, vi } from 'vitest'
import OperationsDialog from '../app/components/operations/OperationsDialog.vue'
import { operations } from '../app/components/operations/desktop'
import type { FiscalStatus } from '../app/components/fiscal/types'
import ReceiptDialog from '../app/components/receipts/ReceiptDialog.vue'
import SpecialReceiptDialog from '../app/components/receipts/SpecialReceiptDialog.vue'
import {
  checkFiscalReceipt,
  parseFiscalCode,
  saleFiscalKinds,
  SPECIAL_KINDS,
  viennaCodeTime,
} from '../app/components/receipts/fiscalCode'
import { fiscalQrMatrix, QR_QUIET_ZONE } from '../app/components/receipts/fiscalQr'
import type { FiscalReceipt, FiscalReceiptKind, ReceiptMode } from '../app/components/receipts/receipt'
import type { SaleRecord } from '../app/components/register/types'

enableAutoUnmount(afterEach)
afterEach(() => vi.restoreAllMocks())

/**
 * Unveränderte QR-Code-Inhalte aus den Referenzausgaben des BMF-Mustercodes
 * (github.com/BMF-RKSV-Technik/at-registrierkassen-mustercode, V1.0.0,
 * Szenario 1, offenes System, Apache License 2.0). Sie wurden nicht von dieser
 * Kasse erzeugt und dienen als unabhängige Referenz.
 */
const BMF = {
  start: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-1_2016-03-11T03:57:08_0,00_0,00_0,00_0,00_0,00_4r1iIdZG_82424e8077297aa3_cg8hNU5ihto=_rKThZdYRoO4cyowsAK3KQjmgXg9cA3XmGVnR53EtYloroivDePObBTlGy6XhAOx2d4ZROEMcGI5crmBGLo0mBA==',
  sale: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-13_2016-03-23T16:09:20_19,30_34,21_140,19_137,13_43,93_rwOkdA46_c5eeae4332ea7712_zil46NTI8l0=_g1KV0SIWDhNljd1Hchd7SNgCusnzNfQ+Qauc8/dpoEbQEGpbWEFJuIWc8QsO9+YDrirfagt1WArPjB88GJlS9Q==',
  saleOutage: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-6_2016-03-16T09:02:13_120,34_21,49_135,72_34,39_193,07_k8wUAFWM_495b0098121676e3_AGrKYU8+MOs=_U2ljaGVyaGVpdHNlaW5yaWNodHVuZyBhdXNnZWZhbGxlbg==',
  reversalOutage: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-10_2016-03-20T13:06:17_117,75_-37,11_3,58_27,10_-13,90_U1RP_495b0098121676e3_lTikgw1l/E4=_U2ljaGVyaGVpdHNlaW5yaWNodHVuZyBhdXNnZWZhbGxlbg==',
  reversal: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-29_2016-04-09T08:25:36_140,50_47,03_-26,30_155,91_47,97_U1RP_82424e8077297aa3_qy0WvqvoxoI=_Y0CejOHCM/8qmnRnKzEUITICmN8FH3KPivI/hlUxvKtDtKRKh6e/2arDrbMx2DrtK1wXygAWcZ0LEd64JqMfIA==',
  training: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-22_2016-04-02T01:18:29_179,62_127,72_25,51_189,15_30,78_VFJB_82424e8077297aa3_21jWNIIbYI8=_+3oRaukopemWYW2WsL/1fTYinnP9R24vCbUDE2NLJkI69ZNBkI1oX1j4W8rGSOZ31S9fWIRiRGh58B5HwWnFVg==',
  zero: '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-7_2016-03-17T10:03:14_0,00_0,00_0,00_0,00_0,00_albA1sjA_c5eeae4332ea7712_fAo1IqNQ7lo=_brjIyZjzniXjq3vVfOKBU3QPX7XWmHgtbYXEuwGAJnx1tmKQqSMBBhxRk7qBH8BJlbY0R9pjRq48nyi03+BQ6g==',
} as const

/** Fiskalbeleg mit den Angaben, die dem Referenzcode entsprechen (Zeit als UTC). */
function fiscal(kind: FiscalReceiptKind, qrPayload: string, issuedAt: string, extra: Partial<FiscalReceipt> = {}): FiscalReceipt {
  const fields = qrPayload.slice(1).split('_')
  return {
    kind,
    receiptId: fields[2]!,
    registerId: fields[1]!,
    issuedAt,
    qrPayload,
    signatureFailed: atob(fields[12]!) === 'Sicherheitseinrichtung ausgefallen',
    ...extra,
  }
}

const FISCAL = {
  start: fiscal('start', BMF.start, '2016-03-11T02:57:08.000Z'),
  sale: fiscal('sale', BMF.sale, '2016-03-23T15:09:20.000Z'),
  saleOutage: fiscal('sale', BMF.saleOutage, '2016-03-16T08:02:13.000Z'),
  reversal: fiscal('reversal', BMF.reversal, '2016-04-09T06:25:36.000Z'),
  reversalOutage: fiscal('reversal', BMF.reversalOutage, '2016-03-20T12:06:17.000Z'),
  training: fiscal('training', BMF.training, '2016-04-01T23:18:29.000Z'),
  zero: fiscal('zero', BMF.zero, '2016-03-17T09:03:14.000Z'),
}

const business = { name: 'Imbuss am Markt', address: 'Marktplatz 1\n1010 Wien', registerId: 'K1' }

function text(wrapper: VueWrapper): string {
  return wrapper.text().replace(/\u00a0/g, ' ').replace(/\s+/g, ' ')
}

function sale(overrides: Partial<SaleRecord> = {}): SaleRecord {
  return {
    saleId: 41,
    requestId: 'req-41',
    createdAt: '2016-03-23T15:09:20.000Z',
    lines: [{
      lineId: 'l-1', productId: 'kaesekrainer', name: 'Käsekrainer', unitPriceCents: 37476, quantity: 1,
      extras: [], note: '', vatRate: 10,
    }],
    payments: [{ method: 'cash', amountCents: 37476, tenderedCents: 40000, confirmed: true }],
    totalCents: 37476,
    vatBreakdown: [{ vatRate: 10, grossCents: 37476, netCents: 34069, vatCents: 3407 }],
    isReversal: false,
    isReversed: false,
    reversalReason: null,
    reversedBySaleId: null,
    fiscal: FISCAL.sale,
    ...overrides,
  }
}

function mountReceipt(record: SaleRecord, mode: ReceiptMode = 'original') {
  return mount(ReceiptDialog, { props: { sale: record, business, mode }, global: { stubs: { teleport: true } } })
}

function mountSpecial(receipt: FiscalReceipt) {
  return mount(SpecialReceiptDialog, { props: { fiscal: receipt, business }, global: { stubs: { teleport: true } } })
}

/**
 * Rastert das gerenderte SVG (nicht die interne Matrix) und decodiert es mit
 * jsQR, einem von der Erzeugerbibliothek unabhängigen Decoder.
 */
function decodeRenderedQr(wrapper: VueWrapper): { data: string, size: number, quietZoneClear: boolean } {
  const svg = wrapper.find('svg.fiscal-qr')
  expect(svg.exists()).toBe(true)
  const size = Number(svg.attributes('viewBox')!.split(' ')[2])
  const d = svg.find('path').attributes('d')!
  const dark = new Set<string>()
  for (const match of d.matchAll(/M(\d+) (\d+)h1v1h-1z/g)) dark.add(`${match[1]},${match[2]}`)
  const scale = 4
  const width = size * scale
  const pixels = new Uint8ClampedArray(width * width * 4).fill(255)
  let quietZoneClear = true
  for (const key of dark) {
    const [x, y] = key.split(',').map(Number) as [number, number]
    if (x < QR_QUIET_ZONE || y < QR_QUIET_ZONE || x >= size - QR_QUIET_ZONE || y >= size - QR_QUIET_ZONE) quietZoneClear = false
    for (let dy = 0; dy < scale; dy++) {
      for (let dx = 0; dx < scale; dx++) {
        const offset = ((y * scale + dy) * width + x * scale + dx) * 4
        pixels[offset] = pixels[offset + 1] = pixels[offset + 2] = 0
      }
    }
  }
  const result = jsQR(pixels, width, width, { inversionAttempts: 'dontInvert' })
  return { data: result?.data ?? '', size, quietZoneClear }
}

describe('Maschinenlesbarer Code (BMF-Referenz)', () => {
  it('liest alle Referenzcodes und erkennt Storno, Training und Ausfall', () => {
    const sale = parseFiscalCode(BMF.sale)
    expect(sale).toMatchObject({
      suite: 'R1-AT100',
      registerId: 'CASHBOX-DEMO-1',
      receiptId: 'CASHBOX-DEMO-1-Receipt-ID-13',
      localTime: '2016-03-23T16:09:20',
      amountsCents: [1930, 3421, 14019, 13713, 4393],
      turnover: 'encrypted',
      certificateSerial: 'c5eeae4332ea7712',
      outage: false,
    })
    expect(parseFiscalCode(BMF.reversalOutage)).toMatchObject({ turnover: 'storno', outage: true, amountsCents: [11775, -3711, 358, 2710, -1390] })
    expect(parseFiscalCode(BMF.training)).toMatchObject({ turnover: 'training', outage: false })
    expect(parseFiscalCode(BMF.start)).toMatchObject({ amountsCents: [0, 0, 0, 0, 0], outage: false })
  })

  it('lehnt beschädigte Codes ab', () => {
    expect(parseFiscalCode(BMF.sale.slice(1))).toMatch(/mit „_“ beginnen/)
    expect(parseFiscalCode(BMF.sale.replace('_19,30_', '_19,3_'))).toMatch(/Betrag/)
    expect(parseFiscalCode(BMF.sale.replace('2016-03-23T16:09:20', '2016-02-30T16:09:20'))).toMatch(/Belegzeit/)
    expect(parseFiscalCode(BMF.sale.replace('_zil46NTI8l0=_', '_zil46N_'))).toMatch(/Felder|Verkettung/)
    expect(parseFiscalCode(BMF.sale.replace('R1-AT100', 'R9-AT100'))).toMatch(/Signatursuite/)
    expect(parseFiscalCode(`${BMF.sale.slice(0, -2)}`)).toMatch(/Signatur/)
    expect(parseFiscalCode('')).toMatch(/beginnen/)
  })

  it('rechnet Wiener Ortszeit inklusive Sommerzeit um', () => {
    expect(viennaCodeTime('2016-03-23T15:09:20.000Z')).toBe('2016-03-23T16:09:20')
    expect(viennaCodeTime('2016-04-01T23:18:29.000Z')).toBe('2016-04-02T01:18:29')
    expect(viennaCodeTime('kein Datum')).toBeNull()
  })

  it.each(Object.entries(FISCAL))('akzeptiert stimmige Daten: %s', (name, receipt) => {
    const kinds = name.startsWith('sale') ? saleFiscalKinds(false) : name.startsWith('reversal') ? saleFiscalKinds(true) : SPECIAL_KINDS
    expect(checkFiscalReceipt(receipt, { kinds })).toMatchObject({ ok: true })
  })

  it('meldet unvollständige oder widersprüchliche Fiskaldaten', () => {
    const kinds = saleFiscalKinds(false)
    const problems = (receipt: FiscalReceipt | null, totalCents?: number) => {
      const result = checkFiscalReceipt(receipt, { kinds, totalCents })
      return result.ok ? [] : result.problems
    }
    expect(problems(null)).toEqual(['Fiskaldaten fehlen.'])
    expect(problems({ ...FISCAL.sale, qrPayload: '' })).toContain('Maschinenlesbarer Code fehlt.')
    expect(problems({ ...FISCAL.sale, receiptId: '' })).toContain('Fiskalische Belegnummer fehlt.')
    expect(problems({ ...FISCAL.sale, registerId: 'ANDERE-KASSE' })).toContain('Kassen-ID weicht vom Code ab.')
    expect(problems({ ...FISCAL.sale, issuedAt: '2016-03-23T16:09:20.000Z' })).toContain('Belegzeit weicht vom Code ab.')
    expect(problems({ ...FISCAL.sale, signatureFailed: true })).toContain('Signaturstatus weicht vom Code ab.')
    expect(problems({ ...FISCAL.saleOutage, signatureFailed: false })).toContain('Signaturstatus weicht vom Code ab.')
    expect(problems({ ...FISCAL.reversal, kind: 'sale' })).toContain('Storno-Kennzeichen im Code passt nicht zur Belegart.')
    expect(problems({ ...FISCAL.training, kind: 'sale' })).toContain('Trainings-Kennzeichen im Code passt nicht zur Belegart.')
    expect(problems(FISCAL.sale, 37477)).toContain('Betrag im Code weicht vom Beleg ab.')
    expect(problems({ ...FISCAL.start })).toContain('Belegart passt nicht zu diesem Beleg.')
    expect(checkFiscalReceipt({ ...FISCAL.sale, kind: 'monthly' }, { kinds: SPECIAL_KINDS })).toMatchObject({ ok: false, problems: ['Nullbeleg enthält Beträge.'] })
  })
})

describe('QR-Code', () => {
  it('kodiert die gespeicherten Nutzdaten unverändert und mit Ruhezone', () => {
    for (const payload of Object.values(BMF)) {
      const matrix = fiscalQrMatrix(payload)!
      expect(matrix.size).toBe(matrix.modules.length)
      expect(matrix.modules.slice(0, QR_QUIET_ZONE).flat().every(dark => !dark)).toBe(true)
      expect(matrix.modules.every(row => row.slice(-QR_QUIET_ZONE).every(dark => !dark))).toBe(true)
    }
    expect(fiscalQrMatrix('')).toBeNull()
    expect(fiscalQrMatrix('_R1-AT1_Kassé')).toBeNull()
    expect(fiscalQrMatrix('x'.repeat(5000))).toBeNull()
  })

  it.each([
    ['Verkauf', sale()],
    ['Verkauf bei Ausfall', sale({ fiscal: FISCAL.saleOutage, totalCents: 50501 })],
    ['Storno', sale({ isReversal: true, reversalOfSaleId: 40, reversalReason: 'Falsch boniert', totalCents: 36511, fiscal: FISCAL.reversal })],
    ['Storno bei Ausfall', sale({ isReversal: true, reversalOfSaleId: 40, reversalReason: 'Falsch boniert', totalCents: 9742, fiscal: FISCAL.reversalOutage })],
    ['Training', sale({ totalCents: 55278, fiscal: FISCAL.training })],
  ])('decodiert der unabhängige Decoder den gedruckten Code: %s', (_name, record) => {
    const wrapper = mountReceipt(record)
    const decoded = decodeRenderedQr(wrapper)
    expect(decoded.data).toBe(record.fiscal!.qrPayload)
    expect(decoded.quietZoneClear).toBe(true)
  })

  it.each(['start', 'zero'] as const)('decodiert Sonderbelege: %s', (kind) => {
    const decoded = decodeRenderedQr(mountSpecial(FISCAL[kind]))
    expect(decoded.data).toBe(FISCAL[kind].qrPayload)
  })
})

describe('Fiskalischer Kundenbeleg', () => {
  it('druckt Belegnummer, Kassen-ID, Zeitpunkt und Belegart ohne Demokennzeichnung', async () => {
    const print = vi.spyOn(window, 'print').mockImplementation(() => {})
    const wrapper = mountReceipt(sale())
    const content = text(wrapper)
    expect(wrapper.find('h2').text()).toBe('Beleg Nr. CASHBOX-DEMO-1-Receipt-ID-13')
    expect(wrapper.find('.fiscal-kind').text()).toBe('Beleg')
    expect(wrapper.find('.fiscal-receipt-id').text()).toBe('CASHBOX-DEMO-1-Receipt-ID-13')
    expect(wrapper.find('.fiscal-register-id').text()).toBe('CASHBOX-DEMO-1')
    expect(wrapper.find('.fiscal-issued-at').text()).toBe('23.03.2016, 16:09:20')
    expect(content).not.toContain('DEMO –')
    expect(content).not.toContain('Sicherheitseinrichtung ausgefallen')
    expect(content).not.toContain('Kasse: K1')
    expect(wrapper.find('.receipt-number').text()).toBe('41')
    await wrapper.find('.receipt-print-button').trigger('click')
    expect(print).toHaveBeenCalledTimes(1)
    expect(wrapper.emitted('printed')).toBeUndefined()
    await wrapper.find('.receipt-printed-button').trigger('click')
    expect(wrapper.emitted('printed')).toHaveLength(1)
  })

  it('kennzeichnet Ausfallbelege gut sichtbar', () => {
    const wrapper = mountReceipt(sale({ fiscal: FISCAL.saleOutage, totalCents: 50501 }))
    const outage = wrapper.findAll('.fiscal-outage')
    expect(outage).toHaveLength(2)
    expect(outage[0]!.text()).toBe('SICHERHEITSEINRICHTUNG AUSGEFALLEN')
    expect(wrapper.find('.fiscal-code .fiscal-outage').text()).toBe('Sicherheitseinrichtung ausgefallen')
  })

  it('zeigt Storno- und Trainingsbelege mit zutreffender Belegart', () => {
    const reversal = mountReceipt(sale({
      saleId: 44, isReversal: true, reversalOfSaleId: 41, reversalReason: 'Falsch boniert', totalCents: 36511, fiscal: FISCAL.reversal,
    }))
    expect(reversal.find('h2').text()).toBe('Stornobeleg Nr. CASHBOX-DEMO-1-Receipt-ID-29')
    expect(reversal.find('.fiscal-kind').text()).toBe('Stornobeleg')
    expect(reversal.find('.receipt-original-ref').text()).toBe('41')
    expect(text(reversal)).toContain('Storno zu Vorgang Nr.')
    expect(text(reversal)).toContain('STORNO – GEGENBUCHUNG')

    const training = mountReceipt(sale({ totalCents: 55278, fiscal: FISCAL.training }))
    expect(training.find('.fiscal-kind').text()).toBe('Trainingsbeleg')
    expect(training.find('.fiscal-training').text()).toBe('TRAININGSBUCHUNG – KEIN UMSATZ')
  })

  it('kennzeichnet Nachdrucke als Kopie und behält den QR-Code', async () => {
    vi.spyOn(window, 'print').mockImplementation(() => {})
    const wrapper = mountReceipt(sale(), 'copy')
    expect(wrapper.findAll('.receipt-copy').map(node => node.text())).toEqual(['KOPIE', 'KOPIE'])
    expect(decodeRenderedQr(wrapper).data).toBe(BMF.sale)
    expect(wrapper.find('.receipt-print-button').text()).toContain('Kopie drucken')
    await wrapper.find('.receipt-print-button').trigger('click')
    expect(wrapper.emitted('printed')).toBeUndefined()
  })

  it.each(['kitchen', 'kitchen-copy'] as const)('druckt Küchenbons ohne Fiskal-QR: %s', (mode) => {
    const wrapper = mountReceipt(sale({ fiscal: { ...FISCAL.sale, qrPayload: 'kaputt' } }), mode)
    expect(wrapper.find('svg.fiscal-qr').exists()).toBe(false)
    expect(wrapper.find('.fiscal-meta').exists()).toBe(false)
    expect(wrapper.find('.receipt-blocked').exists()).toBe(false)
    expect(text(wrapper)).toContain('KÜCHENBON')
    expect(text(wrapper)).toContain('Kein Kundenbeleg')
    expect(text(wrapper)).not.toContain('DEMO –')
    expect(wrapper.find('.receipt-print-button').attributes('disabled')).toBeUndefined()
    if (mode === 'kitchen-copy') expect(text(wrapper)).toContain('NACHDRUCK')
  })

  it.each([
    ['ohne Code', { qrPayload: '' }],
    ['abweichende Kassen-ID', { registerId: 'K2' }],
    ['falscher Signaturstatus', { signatureFailed: true }],
    ['ohne Belegnummer', { receiptId: '' }],
  ])('sperrt den Druck bei unvollständigen Fiskaldaten: %s', async (_name, patch) => {
    const print = vi.spyOn(window, 'print').mockImplementation(() => {})
    const wrapper = mountReceipt(sale({ fiscal: { ...FISCAL.sale, ...patch } }))
    expect(wrapper.find('.receipt-blocked').text()).toContain('Beleg kann nicht gedruckt werden')
    expect(wrapper.find('.receipt-paper').exists()).toBe(false)
    expect(wrapper.find('svg.fiscal-qr').exists()).toBe(false)
    expect(wrapper.find('.receipt-print-button').attributes('disabled')).toBeDefined()
    await wrapper.find('.receipt-print-button').trigger('click')
    expect(print).not.toHaveBeenCalled()
    expect(wrapper.emitted('printed')).toBeUndefined()
  })

  it('sperrt den Druck, wenn der Betrag nicht zum Code passt', () => {
    const wrapper = mountReceipt(sale({ totalCents: 37400 }))
    expect(wrapper.find('.receipt-blocked').text()).toContain('Betrag im Code weicht vom Beleg ab.')
  })

  it('sperrt den Druck, wenn sich der QR-Code nicht erzeugen lässt', () => {
    // Ein zu langer, aber formal gültiger Code ist nicht kodierbar.
    const longId = 'A'.repeat(64)
    const payload = BMF.sale.replace(/CASHBOX-DEMO-1-Receipt-ID-13/, longId).replace('_rwOkdA46_', `_${'QUJD'.repeat(700)}_`)
    const wrapper = mountReceipt(sale({ fiscal: { ...FISCAL.sale, receiptId: longId, qrPayload: payload } }))
    expect(wrapper.find('.receipt-blocked').text()).toContain('QR-Code konnte nicht erzeugt werden.')
    expect(wrapper.find('.receipt-print-button').attributes('disabled')).toBeDefined()
  })
})

describe('Demo-Altbelege', () => {
  it.each([undefined, null])('bleiben ohne Fiskaldaten als Demo gekennzeichnet (%s)', (value) => {
    const wrapper = mountReceipt(sale({ fiscal: value }))
    expect(wrapper.findAll('.receipt-demo').map(node => node.text())).toEqual(['DEMO – KEIN FISKALBELEG', 'DEMO – KEIN FISKALBELEG'])
    expect(wrapper.find('svg.fiscal-qr').exists()).toBe(false)
    expect(wrapper.find('h2').text()).toBe('Beleg Nr. 41')
    expect(text(wrapper)).toContain('Kasse: K1')
    expect(wrapper.find('.receipt-print-button').attributes('disabled')).toBeUndefined()
  })
})

describe('Sonderbelege', () => {
  const special = (kind: FiscalReceiptKind) => ({ ...FISCAL.zero, kind })

  it.each([
    ['start', 'Startbeleg', 'BMF-Belegcheck-App'],
    ['zero', 'Nullbeleg', 'Nullbeleg ohne Umsatz'],
    ['monthly', 'Monatsbeleg', 'Monatsende'],
    ['annual', 'Jahresbeleg', 'BMF-Belegcheck-App'],
    ['closing', 'Schlussbeleg', 'Außerbetriebnahme'],
    ['recovery', 'Sammelbeleg', 'Wiederinbetriebnahme'],
  ] as const)('zeigt %s mit Belegart, Betrag 0 und Hinweis', (kind, label, hint) => {
    const wrapper = mountSpecial(kind === 'start' ? FISCAL.start : special(kind))
    expect(wrapper.find('h2').text()).toContain(`${label} Nr.`)
    expect(wrapper.find('.special-kind').text()).toBe(label.toUpperCase())
    expect(wrapper.find('.fiscal-kind').text()).toBe(label)
    expect(wrapper.find('.special-total').text().replace(/\u00a0/g, ' ')).toBe('€ 0,00')
    expect(wrapper.find('.special-hint').text()).toContain(hint)
    expect(wrapper.find('.fiscal-register-id').text()).toBe('CASHBOX-DEMO-1')
    expect(text(wrapper)).not.toContain('DEMO –')
  })

  it('zeigt einen Trainingsbeleg mit Trainingskennzeichnung', () => {
    const wrapper = mountSpecial(FISCAL.training)
    expect(wrapper.find('.fiscal-training').exists()).toBe(true)
    expect(wrapper.find('.special-total').text().replace(/\u00a0/g, ' ')).toBe('€ 552,78')
  })

  it('kennzeichnet einen Sonderbeleg während des Ausfalls', () => {
    const outageZero = '_R1-AT100_CASHBOX-DEMO-1_CASHBOX-DEMO-1-Receipt-ID-7_2016-03-17T10:03:14_0,00_0,00_0,00_0,00_0,00_albA1sjA_c5eeae4332ea7712_fAo1IqNQ7lo=_U2ljaGVyaGVpdHNlaW5yaWNodHVuZyBhdXNnZWZhbGxlbg=='
    const wrapper = mountSpecial({ ...FISCAL.zero, qrPayload: outageZero, signatureFailed: true })
    expect(wrapper.findAll('.fiscal-outage')).toHaveLength(2)
  })

  it('fordert zur Druckkontrolle auf und sperrt Sammelbelege mit Beträgen und Verkaufsbelege', async () => {
    const print = vi.spyOn(window, 'print').mockImplementation(() => {})
    const ok = mountSpecial(FISCAL.start)
    await ok.find('.receipt-print-button').trigger('click')
    expect(print).toHaveBeenCalledTimes(1)
    expect(ok.emitted('printed')).toBeUndefined()
    expect(ok.text()).toContain('Ausdruck prüfen')

    const withAmounts = mountSpecial({ ...FISCAL.sale, kind: 'recovery' })
    expect(withAmounts.find('.receipt-blocked').text()).toContain('Nullbeleg enthält Beträge.')
    expect(withAmounts.find('.receipt-print-button').attributes('disabled')).toBeDefined()

    const saleKind = mountSpecial(FISCAL.sale)
    expect(saleKind.find('.receipt-blocked').text()).toContain('Belegart passt nicht')
    await saleKind.find('.receipt-print-button').trigger('click')
    expect(print).toHaveBeenCalledTimes(1)
  })

  it('schließt per Schaltfläche und Escape', async () => {
    const wrapper = mountSpecial(FISCAL.start)
    await wrapper.find('.receipt-secondary').trigger('click')
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }))
    expect(wrapper.emitted('close')).toHaveLength(2)
  })
})


it('öffnet den gespeicherten Startbeleg über Schicht → RKSV mit seinem QR-Code', async () => {
  const receipt = fiscal('start', BMF.start, '2016-03-11T02:57:08Z')
  const startReceipt = { kind: 'start' as const, receiptNumber: receipt.receiptId, createdAt: receipt.issuedAt, totalCents: 0, signatureFailed: false, qrPayload: BMF.start }
  const state: FiscalStatus = {
    mode: 'production', business: null, registerId: receipt.registerId, signerOptions: [], signer: null, cardPin: { configured: false, sessionOnly: false },
    aesChecksum: null, startReceipt, registration: null, startVerification: null, outage: null,
    due: { monthly: null, annual: null }, annualVerificationPending: null, lastReceipt: startReceipt, lastDepExportAt: null,
  }
  const storage = {
    ...operations, getShift: async () => null, listShifts: async () => [], movementJournal: undefined,
    business: async () => ({ ...business, registerId: receipt.registerId }),
    fiscal: { ...operations.fiscal!, status: async () => state, findSpecial: vi.fn(async () => startReceipt) },
  }
  const wrapper = mount(OperationsDialog, { props: { storage }, global: { stubs: { teleport: true } } })
  await flushPromises()
  await wrapper.get('.ops-tab--fiscal').trigger('click')
  await flushPromises()
  await wrapper.get('.fiscal-panel input[inputmode="numeric"]').setValue('1')
  await wrapper.get('.fiscal-panel form').trigger('submit')
  await flushPromises()
  expect(storage.fiscal.findSpecial).toHaveBeenCalledWith('1')
  expect(wrapper.get('.special-paper').text()).toContain(receipt.receiptId)
  expect(wrapper.get('.special-paper .fiscal-qr').exists()).toBe(true)
})

describe('Sonderbelegdialog Tastatur', () => {
  it('hält den Fokus in der Vorschau und gibt ihn beim Schließen zurück', async () => {
    const opener = document.createElement('button')
    document.body.append(opener)
    opener.focus()
    const wrapper = mount(SpecialReceiptDialog, { props: { fiscal: FISCAL.start, business }, attachTo: document.body })
    await wrapper.vm.$nextTick()
    const root = document.querySelector<HTMLElement>('[aria-labelledby="special-receipt-title"]')!
    expect(document.activeElement).toBe(root)
    const buttons = [...root.querySelectorAll<HTMLButtonElement>('button:not([disabled])')]
    buttons.at(-1)!.focus()
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', cancelable: true }))
    expect(document.activeElement).toBe(buttons[0])
    opener.focus()
    expect(root.contains(document.activeElement)).toBe(true)
    wrapper.unmount()
    await new Promise(resolve => setTimeout(resolve))
    expect(document.activeElement).toBe(opener)
    opener.remove()
  })
})

it('druckt den Abschlusszeitraum und die Referenz eines Ersatzbelegs', () => {
  const annual = mountSpecial({ ...FISCAL.zero, kind: 'annual', period: '2025-12', replaces: '3' })
  expect(annual.get('.receipt-paper').text()).toContain('Abschlusszeitraum 2025-12')
  expect(annual.get('.receipt-paper').text()).toContain('Ersatz für Jahresbeleg Nr. 3')
})
