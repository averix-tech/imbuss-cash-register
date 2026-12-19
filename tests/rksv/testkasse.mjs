// Testmaterial-Erzeuger für die Referenzprüfung – NUR für Tests.
//
// Erzeugt RKSV-Belege nach der Detailspezifikation mit zur Laufzeit erzeugten
// Schlüsseln (keine gespeicherten privaten Schlüssel) und unabhängig von den
// Kassenmodulen. Optional erstellt `erzeugeZertifikate` per OpenSSL-CLI eine
// Test-CA mit Signaturzertifikat in einem temporären Verzeichnis.

import { createCipheriv, createHash, createPrivateKey, generateKeyPairSync, randomBytes, sign, X509Certificate } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { Buffer } from 'node:buffer'

import { AUSFALL_WERT, JWS_HEADER, STORNO_KENNZEICHEN, TRAINING_KENNZEICHEN } from './rksv-pruefung.mjs'

const sha256 = (d) => createHash('sha256').update(d).digest()
const kette = (t) => sha256(Buffer.from(t, 'utf8')).subarray(0, 8).toString('base64')

export function betragText(cent) {
  const abs = cent < 0 ? -cent : cent
  return `${cent < 0 ? '-' : ''}${Math.floor(abs / 100)},${String(abs % 100).padStart(2, '0')}`
}

function zaehlerVerschluesseln(aes, kassenId, nr, wert, laenge) {
  let v = BigInt(wert)
  if (v < 0n) v += 1n << BigInt(laenge * 8)
  const klar = Buffer.alloc(laenge)
  for (let i = laenge - 1; i >= 0; i -= 1) {
    klar[i] = Number(v & 0xFFn)
    v >>= 8n
  }
  const iv = sha256(Buffer.from(kassenId + nr, 'utf8')).subarray(0, 16)
  const c = createCipheriv('aes-256-ctr', aes, iv)
  return Buffer.concat([c.update(klar), c.final()]).toString('base64')
}

/** Testkasse: erzeugt eine fortlaufende Belegkette. */
export class TestKasse {
  constructor({ kassenId = 'TEST-KASSE-1', zda = 'AT0', seriennummer = 'U:ATU12345678-K1', laenge = 8,
    privaterSchluessel = null, zertifikat = '', zertifizierungsstellen = [] } = {}) {
    this.kassenId = kassenId
    this.zda = zda
    this.seriennummer = seriennummer
    this.laenge = laenge
    this.aes = randomBytes(32)
    if (privaterSchluessel) {
      this.privat = privaterSchluessel
    } else {
      const paar = generateKeyPairSync('ec', { namedCurve: 'prime256v1' })
      this.privat = paar.privateKey
      this.oeffentlich = paar.publicKey
    }
    this.zertifikat = zertifikat
    this.zertifizierungsstellen = zertifizierungsstellen
    this.zaehler = 0
    this.vorige = null
    this.nummer = 0
    this.zeit = Date.UTC(2026, 6, 6, 10, 0, 0)
    this.eintraege = []
    /** Fehlerbilder für Negativtests */
    this.fehler = { trainingZaehlt: false, stornoZaehltNicht: false }
  }

  get aesBase64() {
    return this.aes.toString('base64')
  }

  /** Öffentlicher Schlüssel als Zuordnung im BMF-Format. */
  schluesselDatei() {
    return {
      certificateOrPublicKeyMap: {
        [this.seriennummer]: {
          id: this.seriennummer,
          signatureDeviceType: 'PUBLIC_KEY',
          signatureCertificateOrPublicKey: this.oeffentlich.export({ type: 'spki', format: 'der' }).toString('base64'),
        },
      },
    }
  }

  /**
   * @param {'start'|'standard'|'storno'|'training'|'null'} art
   * @param {number[]} betraege fünf Cent-Beträge (Normal, Ermäßigt-1, Ermäßigt-2, Null, Besonders)
   */
  beleg(art, betraege = [0, 0, 0, 0, 0], { ausfall = false, belegnummer = null, verkettung = null } = {}) {
    this.nummer += 1
    const nr = belegnummer ?? String(this.nummer)
    this.zeit += 60_000
    const zeit = new Date(this.zeit).toISOString().slice(0, 19)
    const summe = betraege.reduce((a, b) => a + b, 0)
    if (art === 'standard' || (art === 'storno' && !this.fehler.stornoZaehltNicht) ||
      (art === 'training' && this.fehler.trainingZaehlt)) {
      this.zaehler += summe
    }
    const zaehlerFeld = art === 'storno' ? STORNO_KENNZEICHEN : art === 'training' ? TRAINING_KENNZEICHEN
      : zaehlerVerschluesseln(this.aes, this.kassenId, nr, this.zaehler, this.laenge)
    const kettenwert = verkettung ?? (this.vorige === null ? kette(this.kassenId) : kette(this.vorige))
    const nutzdaten = `_R1-${this.zda}_${this.kassenId}_${nr}_${zeit}_${betraege.map(betragText).join('_')}` +
      `_${zaehlerFeld}_${this.seriennummer}_${kettenwert}`
    const eingabe = `${JWS_HEADER}.${Buffer.from(nutzdaten).toString('base64url')}`
    const signatur = ausfall ? Buffer.from(AUSFALL_WERT, 'utf8')
      : sign('sha256', Buffer.from(eingabe), { key: this.privat, dsaEncoding: 'ieee-p1363' })
    const jws = `${eingabe}.${signatur.toString('base64url')}`
    this.vorige = jws
    this.eintraege.push({
      jws,
      qr: `${nutzdaten}_${signatur.toString('base64')}`,
      zertifikat: this.zertifikat,
      zertifizierungsstellen: this.zertifizierungsstellen,
    })
    return jws
  }

  /** Wechsel der Signatureinheit (neue Zertifikatsgruppe), Kette läuft weiter. */
  wechsleEinheit({ privaterSchluessel, zertifikat, seriennummer, zertifizierungsstellen = [] }) {
    this.privat = privaterSchluessel
    this.zertifikat = zertifikat
    this.seriennummer = seriennummer
    this.zertifizierungsstellen = zertifizierungsstellen
  }

  depObjekt() {
    const gruppen = []
    for (const e of this.eintraege) {
      const letzte = gruppen.at(-1)
      if (letzte && letzte.Signaturzertifikat === e.zertifikat &&
        JSON.stringify(letzte.Zertifizierungsstellen) === JSON.stringify(e.zertifizierungsstellen)) {
        letzte['Belege-kompakt'].push(e.jws)
      } else {
        gruppen.push({ Signaturzertifikat: e.zertifikat, Zertifizierungsstellen: [...e.zertifizierungsstellen], 'Belege-kompakt': [e.jws] })
      }
    }
    return { 'Belege-Gruppe': gruppen }
  }

  dep() {
    return JSON.stringify(this.depObjekt(), null, 2)
  }

  qrCodes() {
    return this.eintraege.map((e) => e.qr)
  }
}

/** Ist die OpenSSL-Kommandozeile verfügbar? */
export function opensslVerfuegbar() {
  try {
    execFileSync('openssl', ['version'], { stdio: 'ignore' })
    return true
  } catch {
    return false
  }
}

/**
 * Erzeugt mit OpenSSL eine Test-CA und ein davon ausgestelltes P-256-Signaturzertifikat
 * (Seriennummer `seriennummer`, hex). Alles liegt nur im temporären Verzeichnis.
 */
export function erzeugeZertifikate(seriennummer = '1a2b3c4d') {
  const dir = mkdtempSync(join(tmpdir(), 'rksv-pruefung-'))
  const ssl = (...args) => execFileSync('openssl', args, { cwd: dir, stdio: 'pipe' })
  try {
    ssl('req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes',
      '-keyout', 'ca.key', '-out', 'ca.pem', '-subj', '/CN=Test-CA RKSV-Pruefung/O=Nur Test/C=AT', '-days', '30')
    ssl('req', '-new', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes',
      '-keyout', 'sig.key', '-out', 'sig.csr', '-subj', '/CN=Test-Signatureinheit/O=Nur Test/C=AT')
    ssl('x509', '-req', '-in', 'sig.csr', '-CA', 'ca.pem', '-CAkey', 'ca.key', '-set_serial', `0x${seriennummer}`,
      '-days', '30', '-out', 'sig.pem')
    const der = (datei) => new X509Certificate(readFileSync(join(dir, datei))).raw.toString('base64')
    return {
      privaterSchluessel: createPrivateKey(readFileSync(join(dir, 'sig.key'))),
      zertifikat: der('sig.pem'),
      ca: der('ca.pem'),
      seriennummer,
    }
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}
