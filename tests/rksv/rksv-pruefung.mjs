#!/usr/bin/env node
// Unabhängige Referenzprüfung für RKSV-DEP-Exporte (Algorithmensuite R1).
//
// Nutzt ausschließlich Node.js-Standardmodule (node:crypto, node:fs) und keine
// Module der Kasse. Grundlagen: RKSV samt Anlage (Detailspezifikation), BMF
// „Festlegungen zu Detailfragen der RKSV“ V1.2, BMF-Mustercode
// (github.com/BMF-RKSV-Technik/at-registrierkassen-mustercode).
// Aufruf und Exitcodes: siehe README.md in diesem Verzeichnis.

import { createDecipheriv, createHash, createPublicKey, verify, X509Certificate } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { Buffer } from 'node:buffer'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

export const EXIT = Object.freeze({ GUELTIG: 0, ABGELEHNT: 1, AUFRUFFEHLER: 2, EINGABEFEHLER: 3 })

export const JWS_HEADER = 'eyJhbGciOiJFUzI1NiJ9'
export const AUSFALL_WERT = 'Sicherheitseinrichtung ausgefallen'
export const STORNO_KENNZEICHEN = 'U1RP' // Base64("STO")
export const TRAINING_KENNZEICHEN = 'VFJB' // Base64("TRA")

const BETRAG = /^-?(0|[1-9][0-9]*),[0-9]{2}$/
const ZEIT = /^([0-9]{4})-([0-9]{2})-([0-9]{2})T([0-9]{2}):([0-9]{2}):([0-9]{2})$/
const B64URL = /^[A-Za-z0-9_-]+$/
const B64 = /^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/
const FELDNAMEN = ['Betrag-Satz-Normal', 'Betrag-Satz-Ermaessigt-1', 'Betrag-Satz-Ermaessigt-2',
  'Betrag-Satz-Null', 'Betrag-Satz-Besonders']

const b64urlEncode = (buf) => Buffer.from(buf).toString('base64url')
const b64Decode = (text) => (B64.test(text) ? Buffer.from(text, 'base64') : null)
const b64urlDecode = (text) => (B64URL.test(text) ? Buffer.from(text, 'base64url') : null)
const sha256 = (data) => createHash('sha256').update(data).digest()

/** Verkettungswert: erste 8 Byte von SHA-256, Base64. */
export function verkettungswert(text) {
  return sha256(Buffer.from(text, 'utf8')).subarray(0, 8).toString('base64')
}

/** Prüfwert des AES-Schlüssels laut BMF (erste 3 Byte SHA-256 über den Base64-Text). */
export function aesPruefwert(base64Schluessel) {
  return sha256(Buffer.from(base64Schluessel, 'utf8')).subarray(0, 3).toString('base64').replace(/=/g, '')
}

/** Cent-Betrag aus „-12,34“. */
export function betragInCent(text) {
  if (!BETRAG.test(text)) return null
  const negativ = text.startsWith('-')
  const [euro, cent] = text.replace('-', '').split(',')
  const wert = BigInt(euro) * 100n + BigInt(cent)
  return negativ ? -wert : wert
}

/** Entschlüsselt den Umsatzzähler (AES-256-ICM, IV = SHA-256(Kassen-ID ‖ Belegnummer)[0..16]). */
export function entschluesseleZaehler(aesSchluessel, kassenId, belegnummer, base64Wert) {
  const daten = b64Decode(base64Wert)
  if (!daten || daten.length < 5 || daten.length > 16) return null
  const iv = sha256(Buffer.from(kassenId + belegnummer, 'utf8')).subarray(0, 16)
  const decipher = createDecipheriv('aes-256-ctr', aesSchluessel, iv)
  const klar = Buffer.concat([decipher.update(daten), decipher.final()])
  let wert = 0n
  for (const byte of klar) wert = (wert << 8n) | BigInt(byte)
  const bits = BigInt(klar.length * 8)
  if (klar[0] & 0x80) wert -= 1n << bits
  return wert
}

/** Zerlegt den maschinenlesbaren Code (ohne Signatur) in seine 12 Felder. */
export function zerlegeNutzdaten(nutzdaten) {
  if (!nutzdaten.startsWith('_')) return { fehler: 'Code beginnt nicht mit „_“' }
  const felder = nutzdaten.slice(1).split('_')
  if (felder.length !== 12) return { fehler: `12 Felder erwartet, ${felder.length} gefunden` }
  const [suite, kassenId, belegnummer, zeit, ...rest] = felder
  const betraegeText = rest.slice(0, 5)
  const [zaehler, seriennummer, verkettung] = rest.slice(5)
  const zda = /^R1-(AT[0-9]{1,3})$/.exec(suite)
  if (!zda) return { fehler: `Algorithmuskennzeichen „${suite}“ ist nicht R1-ATn` }
  return { zda: zda[1], kassenId, belegnummer, zeit, betraegeText, zaehler, seriennummer, verkettung }
}

const wien = new Intl.DateTimeFormat('sv-SE', {
  timeZone: 'Europe/Vienna', year: 'numeric', month: '2-digit', day: '2-digit',
  hourCycle: 'h23', hour: '2-digit', minute: '2-digit', second: '2-digit',
})

function gueltigeZeit(text) {
  const m = ZEIT.exec(text)
  if (!m) return false
  const [, j, mo, t, h, mi, s] = m.map(Number)
  const d = new Date(Date.UTC(j, mo - 1, t, h, mi, s))
  return d.getUTCFullYear() === j && d.getUTCMonth() === mo - 1 && d.getUTCDate() === t &&
    d.getUTCHours() === h && d.getUTCMinutes() === mi && d.getUTCSeconds() === s
}

function normalisiereSeriennummer(text) {
  const t = String(text).trim().replace(/^0x/i, '').replace(/^0+/, '').toLowerCase()
  return t === '' ? '0' : t
}

/** Öffentlicher Schlüssel aus Base64 (Zertifikat oder SubjectPublicKeyInfo). */
export function oeffentlicherSchluessel(base64Der) {
  const der = b64Decode(String(base64Der).trim())
  if (!der) throw new Error('nicht Base64-kodiert')
  try {
    const zertifikat = new X509Certificate(der)
    return { schluessel: zertifikat.publicKey, zertifikat }
  } catch {
    return { schluessel: createPublicKey({ key: der, format: 'der', type: 'spki' }), zertifikat: null }
  }
}

function istP256(schluessel) {
  return schluessel.asymmetricKeyType === 'ec' && schluessel.asymmetricKeyDetails?.namedCurve === 'prime256v1'
}

/**
 * Lädt öffentliche Schlüssel: BMF-Format {"certificateOrPublicKeyMap": {id: {signatureCertificateOrPublicKey}}}
 * oder einfache Zuordnung {"<Seriennummer>": "<Base64>"}.
 */
export function ladeSchluesselzuordnung(json) {
  const quelle = json?.certificateOrPublicKeyMap ?? json
  if (!quelle || typeof quelle !== 'object' || Array.isArray(quelle)) {
    throw new Error('Schlüsseldatei muss ein JSON-Objekt sein')
  }
  const zuordnung = new Map()
  for (const [id, eintrag] of Object.entries(quelle)) {
    const wert = typeof eintrag === 'string' ? eintrag : eintrag?.signatureCertificateOrPublicKey
    if (typeof wert !== 'string') throw new Error(`Schlüssel „${id}“ ohne Wert`)
    const { schluessel } = oeffentlicherSchluessel(wert)
    zuordnung.set(id, schluessel)
    if (/^[0-9a-fA-F]+$/.test(id)) zuordnung.set(normalisiereSeriennummer(id), schluessel)
  }
  return zuordnung
}

/** Liest einen AES-Schlüssel aus Text (Base64) oder einem BMF-Container ({"base64AESKey"}). */
export function ladeAesSchluessel(text) {
  let base64 = text.trim()
  if (base64.startsWith('{')) base64 = String(JSON.parse(base64).base64AESKey ?? '').trim()
  const schluessel = b64Decode(base64)
  if (!schluessel || schluessel.length !== 32) throw new Error('AES-Schlüssel muss 256 Bit (Base64) sein')
  return { schluessel, base64 }
}

/** Liest QR-Nutzdaten: JSON-Array (BMF qr-code-rep.json) oder eine Zeile je Beleg. */
export function ladeQrCodes(text) {
  const t = text.trim()
  if (t.startsWith('[')) {
    const liste = JSON.parse(t)
    if (!Array.isArray(liste) || !liste.every((e) => typeof e === 'string')) {
      throw new Error('QR-Datei muss ein JSON-Array aus Zeichenketten sein')
    }
    return liste
  }
  return t.split(/\r?\n/).map((z) => z.trim()).filter(Boolean)
}

/**
 * Prüft einen DEP-Export.
 * @param {string} depText JSON-Text des DEP
 * @param {{aesSchluessel?: Buffer, schluessel?: Map<string, import('node:crypto').KeyObject>,
 *          qrCodes?: string[], auszug?: boolean}} optionen
 */
export function pruefeDep(depText, optionen = {}) {
  const befunde = []
  const hinweise = []
  const statistik = {
    belege: 0, gruppen: 0, signiert: 0, ausfall: 0, storno: 0, training: 0, nullbelege: 0,
    sammelbelege: 0, umsatzzaehlerCent: null, betragssummenCent: [0n, 0n, 0n, 0n, 0n],
  }
  const befund = (pos, nr, text) => befunde.push({ position: pos, belegnummer: nr, text })
  const ergebnis = () => ({
    gueltig: befunde.length === 0,
    befunde,
    hinweise,
    statistik: {
      ...statistik,
      umsatzzaehlerCent: statistik.umsatzzaehlerCent === null ? null : statistik.umsatzzaehlerCent.toString(),
      betragssummenCent: Object.fromEntries(FELDNAMEN.map((n, i) => [n, statistik.betragssummenCent[i].toString()])),
    },
  })

  // 1. Struktur
  let dep
  try {
    dep = JSON.parse(depText)
  } catch (e) {
    befund(null, null, `DEP ist kein gültiges JSON: ${e.message}`)
    return ergebnis()
  }
  if (!dep || typeof dep !== 'object' || Array.isArray(dep)) {
    befund(null, null, 'DEP muss ein JSON-Objekt sein')
    return ergebnis()
  }
  const fremd = Object.keys(dep).filter((k) => k !== 'Belege-Gruppe')
  if (fremd.length) befund(null, null, `Unbekannte Felder auf oberster Ebene: ${fremd.join(', ')}`)
  if (!Array.isArray(dep['Belege-Gruppe']) || dep['Belege-Gruppe'].length === 0) {
    befund(null, null, '„Belege-Gruppe“ fehlt oder ist leer')
    return ergebnis()
  }

  const belege = []
  dep['Belege-Gruppe'].forEach((gruppe, g) => {
    statistik.gruppen += 1
    if (!gruppe || typeof gruppe !== 'object' || Array.isArray(gruppe)) {
      befund(null, null, `Gruppe ${g + 1}: kein Objekt`)
      return
    }
    const erwartet = ['Signaturzertifikat', 'Zertifizierungsstellen', 'Belege-kompakt']
    const schluesselListe = Object.keys(gruppe)
    for (const k of erwartet) if (!(k in gruppe)) befund(null, null, `Gruppe ${g + 1}: Feld „${k}“ fehlt`)
    for (const k of schluesselListe) if (!erwartet.includes(k)) befund(null, null, `Gruppe ${g + 1}: unbekanntes Feld „${k}“`)
    if (typeof gruppe.Signaturzertifikat !== 'string') befund(null, null, `Gruppe ${g + 1}: Signaturzertifikat ist kein Text`)
    if (!Array.isArray(gruppe.Zertifizierungsstellen) || !gruppe.Zertifizierungsstellen.every((z) => typeof z === 'string')) {
      befund(null, null, `Gruppe ${g + 1}: Zertifizierungsstellen ist keine Textliste`)
    }
    if (!Array.isArray(gruppe['Belege-kompakt']) || gruppe['Belege-kompakt'].length === 0 ||
      !gruppe['Belege-kompakt'].every((b) => typeof b === 'string')) {
      befund(null, null, `Gruppe ${g + 1}: Belege-kompakt fehlt, ist leer oder enthält Nicht-Text`)
      return
    }

    // 2. Zertifikatsgruppe
    let gruppenSchluessel = null
    let gruppenSerie = null
    if (typeof gruppe.Signaturzertifikat === 'string' && gruppe.Signaturzertifikat !== '') {
      try {
        const zert = new X509Certificate(b64Decode(gruppe.Signaturzertifikat) ?? Buffer.alloc(0))
        if (!istP256(zert.publicKey)) befund(null, null, `Gruppe ${g + 1}: Zertifikat ohne P-256-Schlüssel`)
        gruppenSchluessel = zert.publicKey
        gruppenSerie = normalisiereSeriennummer(zert.serialNumber)
        const stellen = Array.isArray(gruppe.Zertifizierungsstellen) ? gruppe.Zertifizierungsstellen : []
        stellen.forEach((ca, i) => {
          try {
            const caZert = new X509Certificate(b64Decode(ca) ?? Buffer.alloc(0))
            if (i === 0 && !(zert.checkIssued(caZert) && zert.verify(caZert.publicKey))) {
              befund(null, null, `Gruppe ${g + 1}: Signaturzertifikat ist nicht von der ersten Zertifizierungsstelle ausgestellt`)
            }
          } catch {
            befund(null, null, `Gruppe ${g + 1}: Zertifizierungsstelle ${i + 1} nicht lesbar`)
          }
        })
      } catch {
        befund(null, null, `Gruppe ${g + 1}: Signaturzertifikat nicht lesbar`)
      }
    }
    for (const jws of gruppe['Belege-kompakt']) belege.push({ jws, gruppe: g, gruppenSchluessel, gruppenSerie })
  })
  for (let g = 1; g < dep['Belege-Gruppe'].length; g += 1) {
    const a = dep['Belege-Gruppe'][g - 1]
    const b = dep['Belege-Gruppe'][g]
    if (a?.Signaturzertifikat && a.Signaturzertifikat === b?.Signaturzertifikat) {
      hinweise.push(`Gruppen ${g} und ${g + 1} haben dasselbe Zertifikat (könnten zusammengefasst sein)`)
    }
  }
  statistik.belege = belege.length
  if (belege.length === 0) return ergebnis()

  // 3.–9. Belege
  let kassenId = null
  let vorigeJws = null
  let vorigeZeit = null
  let zaehler = optionen.auszug ? null : 0n
  let imAusfall = false
  const nummern = new Set()
  const qr = optionen.qrCodes
  if (qr && qr.length !== belege.length) {
    befund(null, null, `QR-Datei enthält ${qr.length} Einträge, DEP ${belege.length} Belege`)
  }

  belege.forEach(({ jws, gruppenSchluessel, gruppenSerie }, pos) => {
    const teile = jws.split('.')
    if (teile.length !== 3) {
      befund(pos, null, 'JWS besteht nicht aus drei Teilen')
      vorigeJws = jws
      return
    }
    const [kopf, nutzBase64, sigBase64] = teile
    if (kopf !== JWS_HEADER) befund(pos, null, 'JWS-Header ist nicht {"alg":"ES256"}')
    const nutzBytes = b64urlDecode(nutzBase64)
    const signatur = b64urlDecode(sigBase64)
    if (!nutzBytes || b64urlEncode(nutzBytes) !== nutzBase64) {
      befund(pos, null, 'Nutzdaten nicht kanonisch Base64url-kodiert')
      vorigeJws = jws
      return
    }
    if (!signatur) befund(pos, null, 'Signatur nicht Base64url-kodiert')
    const nutzdaten = nutzBytes.toString('utf8')
    const beleg = zerlegeNutzdaten(nutzdaten)
    if (beleg.fehler) {
      befund(pos, null, beleg.fehler)
      vorigeJws = jws
      return
    }
    const nr = beleg.belegnummer

    // Kopfdaten
    if (kassenId === null) kassenId = beleg.kassenId
    else if (beleg.kassenId !== kassenId) befund(pos, nr, `Kassen-ID „${beleg.kassenId}“ weicht von „${kassenId}“ ab`)
    if (!nr) befund(pos, nr, 'Belegnummer leer')
    if (nummern.has(nr)) befund(pos, nr, 'Belegnummer mehrfach verwendet')
    nummern.add(nr)
    if (!gueltigeZeit(beleg.zeit)) befund(pos, nr, `Belegzeit „${beleg.zeit}“ ungültig`)
    else {
      const utc = ['+02:00', '+01:00'].map(offset => Date.parse(beleg.zeit + offset))
        .find(ms => (vorigeZeit === null || ms >= vorigeZeit) && wien.format(ms).replace(' ', 'T') === beleg.zeit)
      if (utc === undefined) befund(pos, nr, 'Belegzeit liegt vor dem vorigen Beleg oder ist ungültig')
      else vorigeZeit = utc
    }
    if (beleg.zda === 'AT0') {
      if (!/^[SUG]:[^_]+$/.test(beleg.seriennummer)) befund(pos, nr, 'Geschlossenes System (AT0) braucht Ordnungsbegriff {S|U|G}:ID-Schlüssel')
    } else if (!/^[0-9a-fA-F]+$/.test(beleg.seriennummer)) {
      befund(pos, nr, 'Zertifikat-Seriennummer muss hexadezimal (ohne 0x) sein')
    }
    if (gruppenSerie && normalisiereSeriennummer(beleg.seriennummer) !== gruppenSerie) {
      befund(pos, nr, 'Zertifikat-Seriennummer passt nicht zum Gruppenzertifikat')
    }

    // Steuerfelder (Betrag-Satz-Besonders enthält 19 % und seit 1.7.2026 4,9 %)
    const betraege = beleg.betraegeText.map(betragInCent)
    beleg.betraegeText.forEach((t, i) => {
      if (betraege[i] === null) befund(pos, nr, `${FELDNAMEN[i]} „${t}“ ungültig formatiert`)
    })
    const formatOk = betraege.every((b) => b !== null)
    const summe = formatOk ? betraege.reduce((a, b) => a + b, 0n) : null
    const nullbetrag = formatOk && betraege.every((b) => b === 0n)
    if (formatOk) betraege.forEach((b, i) => { statistik.betragssummenCent[i] += b })

    // Kennzeichen und Zähler
    const art = beleg.zaehler === STORNO_KENNZEICHEN ? 'storno'
      : beleg.zaehler === TRAINING_KENNZEICHEN ? 'training' : 'zaehler'
    if (art === 'storno') statistik.storno += 1
    if (art === 'training') statistik.training += 1
    if (art === 'zaehler' && !b64Decode(beleg.zaehler)) befund(pos, nr, 'Umsatzzähler nicht Base64-kodiert')
    if (art !== 'training' && zaehler !== null && summe !== null) zaehler += summe
    if (art === 'zaehler' && optionen.aesSchluessel) {
      const wert = entschluesseleZaehler(optionen.aesSchluessel, beleg.kassenId, nr, beleg.zaehler)
      if (wert === null) befund(pos, nr, 'Umsatzzähler nicht entschlüsselbar (Länge 5–16 Byte)')
      else if (zaehler === null) zaehler = wert
      else if (wert !== zaehler) {
        befund(pos, nr, `Umsatzzähler ${wert} Cent, erwartet ${zaehler} Cent`)
        zaehler = wert
      }
    }
    const istNullbeleg = nullbetrag && art === 'zaehler'
    if (istNullbeleg) statistik.nullbelege += 1

    // Verkettung
    const istStart = pos === 0 && !optionen.auszug
    if (istStart) {
      if (beleg.verkettung !== verkettungswert(beleg.kassenId)) befund(pos, nr, 'Startbeleg ist nicht mit der Kassen-ID verkettet')
      if (!istNullbeleg) befund(pos, nr, 'Erster Beleg ist kein Startbeleg (Nullbeleg mit Umsatzzähler)')
    } else if (vorigeJws !== null && beleg.verkettung !== verkettungswert(vorigeJws)) {
      befund(pos, nr, 'Verkettungswert passt nicht zum vorigen Beleg')
    }
    vorigeJws = jws

    // Signatur bzw. Ausfallwert
    const ausfall = signatur?.toString('utf8') === AUSFALL_WERT
    if (ausfall) {
      statistik.ausfall += 1
      imAusfall = true
      if (istStart) befund(pos, nr, 'Startbeleg muss signiert sein')
      else if (istNullbeleg) befund(pos, nr, 'Nullbeleg ohne Signatur (Sicherheitseinrichtung ausgefallen)')
    } else if (signatur) {
      if (imAusfall) {
        if (istNullbeleg) statistik.sammelbelege += 1
        else befund(pos, nr, 'Nach dem Ausfall fehlt der signierte Sammelbeleg (Nullbeleg)')
        imAusfall = false
      }
      const schluessel = gruppenSchluessel ?? optionen.schluessel?.get(beleg.seriennummer) ??
        optionen.schluessel?.get(normalisiereSeriennummer(beleg.seriennummer))
      if (!schluessel) befund(pos, nr, `Kein öffentlicher Schlüssel für „${beleg.seriennummer}“ – Signatur nicht prüfbar`)
      else if (!istP256(schluessel)) befund(pos, nr, 'Schlüssel ist kein P-256-Schlüssel')
      else if (signatur.length !== 64) befund(pos, nr, `Signatur hat ${signatur.length} statt 64 Byte`)
      else {
        const ok = verify('sha256', Buffer.from(`${kopf}.${nutzBase64}`, 'ascii'),
          { key: schluessel, dsaEncoding: 'ieee-p1363' }, signatur)
        if (ok) statistik.signiert += 1
        else befund(pos, nr, 'ES256-Signatur ungültig')
      }
    }

    // QR-Übereinstimmung
    if (qr && pos < qr.length && signatur) {
      const erwartet = `${nutzdaten}_${signatur.toString('base64')}`
      if (qr[pos] !== erwartet) befund(pos, nr, 'QR-Nutzdaten stimmen nicht mit dem DEP-Beleg überein')
    }
  })
  if (imAusfall) hinweise.push('DEP endet im Ausfall: Sammelbeleg steht noch aus')
  statistik.umsatzzaehlerCent = zaehler
  return ergebnis()
}

const HILFE = `RKSV-DEP-Referenzprüfung (unabhängig, nur Node.js-Standardmodule)

Aufruf:
  node tests/rksv/rksv-pruefung.mjs --dep <dep-export.json> --aes-schluessel <datei>
       [--schluessel <oeffentliche-schluessel.json>] [--qr <qr-datei>] [--auszug] [--json]

  --dep             DEP-Export (JSON, Format laut Detailspezifikation)
  --aes-schluessel  Datei mit dem Base64-AES-Schlüssel (Testschlüssel, separat bereitgestellt)
  --schluessel      Öffentliche Schlüssel/Zertifikate je Seriennummer bzw. Schlüssel-ID
                    (nötig, wenn das DEP keine Signaturzertifikate enthält)
  --qr              QR-Nutzdaten in Belegreihenfolge (JSON-Array oder eine Zeile je Beleg)
  --auszug          DEP beginnt nicht mit dem Startbeleg (Ausschnitt)
  --json            Ergebnis als JSON ausgeben

Exitcodes: 0 gültig, 1 abgelehnt (Befunde), 2 Aufruffehler, 3 Eingabedatei nicht lesbar/ungültig
`

function parseArgs(argv) {
  const opts = { auszug: false, json: false }
  const mitWert = { '--dep': 'dep', '--aes-schluessel': 'aes', '--schluessel': 'schluessel', '--qr': 'qr' }
  for (let i = 0; i < argv.length; i += 1) {
    const a = argv[i]
    if (a === '--hilfe' || a === '--help' || a === '-h') return { hilfe: true }
    if (a === '--auszug') opts.auszug = true
    else if (a === '--json') opts.json = true
    else if (mitWert[a]) {
      const wert = argv[i + 1]
      if (!wert || wert.startsWith('--')) throw new Error(`${a} braucht einen Wert`)
      opts[mitWert[a]] = wert
      i += 1
    } else throw new Error(`Unbekanntes Argument ${a}`)
  }
  if (!opts.dep) throw new Error('--dep fehlt')
  if (!opts.aes) throw new Error('--aes-schluessel fehlt')
  return opts
}

/** CLI-Einstieg; liefert den Exitcode. */
export function main(argv, ausgabe = (t) => process.stdout.write(t), fehler = (t) => process.stderr.write(t)) {
  let opts
  try {
    opts = parseArgs(argv)
  } catch (e) {
    fehler(`Aufruffehler: ${e.message}\n\n${HILFE}`)
    return EXIT.AUFRUFFEHLER
  }
  if (opts.hilfe) {
    ausgabe(HILFE)
    return EXIT.GUELTIG
  }
  let depText
  let aes
  let schluessel
  let qrCodes
  try {
    depText = readFileSync(opts.dep, 'utf8')
    aes = ladeAesSchluessel(readFileSync(opts.aes, 'utf8'))
    if (opts.schluessel) schluessel = ladeSchluesselzuordnung(JSON.parse(readFileSync(opts.schluessel, 'utf8')))
    if (opts.qr) qrCodes = ladeQrCodes(readFileSync(opts.qr, 'utf8'))
  } catch (e) {
    fehler(`Eingabefehler: ${e.message}\n`)
    return EXIT.EINGABEFEHLER
  }
  const ergebnis = pruefeDep(depText, { aesSchluessel: aes.schluessel, schluessel, qrCodes, auszug: opts.auszug })
  if (opts.json) {
    ausgabe(`${JSON.stringify({ ...ergebnis, aesPruefwert: aesPruefwert(aes.base64) }, null, 2)}\n`)
  } else {
    const s = ergebnis.statistik
    ausgabe(`DEP: ${opts.dep}\n`)
    ausgabe(`AES-Prüfwert: ${aesPruefwert(aes.base64)}\n`)
    ausgabe(`Belege: ${s.belege} in ${s.gruppen} Gruppe(n); signiert geprüft: ${s.signiert}, Ausfall: ${s.ausfall}, ` +
      `Sammelbelege: ${s.sammelbelege}, Nullbelege: ${s.nullbelege}, Storno: ${s.storno}, Training: ${s.training}\n`)
    ausgabe(`Umsatzzähler (berechnet): ${s.umsatzzaehlerCent ?? 'unbekannt'} Cent\n`)
    for (const h of ergebnis.hinweise) ausgabe(`Hinweis: ${h}\n`)
    for (const b of ergebnis.befunde) {
      const wo = b.position === null ? 'DEP' : `Beleg ${b.position + 1}${b.belegnummer ? ` (${b.belegnummer})` : ''}`
      ausgabe(`FEHLER ${wo}: ${b.text}\n`)
    }
    ausgabe(ergebnis.gueltig ? 'Ergebnis: GÜLTIG\n' : `Ergebnis: ABGELEHNT (${ergebnis.befunde.length} Befunde)\n`)
  }
  return ergebnis.gueltig ? EXIT.GUELTIG : EXIT.ABGELEHNT
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exitCode = main(process.argv.slice(2))
}
