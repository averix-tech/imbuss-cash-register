// Tests der Referenzprüfung: veröffentlichte BMF-Referenzdaten (gültig) und
// gezielt fehlerhafte Kopien (müssen abgelehnt werden). Ausführen mit
//   node --test tests/rksv/

import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { Buffer } from 'node:buffer'
import process from 'node:process'

import {
  aesPruefwert, AUSFALL_WERT, betragInCent, EXIT, ladeAesSchluessel, ladeQrCodes,
  ladeSchluesselzuordnung, pruefeDep,
} from './rksv-pruefung.mjs'
import { erzeugeZertifikate, opensslVerfuegbar, TestKasse } from './testkasse.mjs'

const HIER = dirname(fileURLToPath(import.meta.url))
const REFERENZ = join(HIER, 'referenz', 'bmf-mustercode-1.0.0')
const SZENARIEN = ['offen-szenario-1', 'offen-szenario-2', 'geschlossen-szenario-1', 'geschlossen-szenario-2']
const CLI = join(HIER, 'rksv-pruefung.mjs')

function referenz(name) {
  const datei = (f) => readFileSync(join(REFERENZ, name, f), 'utf8')
  return {
    depText: datei('dep-export.json'),
    aes: ladeAesSchluessel(datei('test-aes-schluessel.txt')).schluessel,
    schluessel: ladeSchluesselzuordnung(JSON.parse(datei('oeffentliche-schluessel.json'))),
    qr: ladeQrCodes(datei('qr-code-rep.json')),
  }
}

function pruefeReferenz(name, aendern = (dep) => dep, extra = {}) {
  const r = referenz(name)
  const dep = aendern(JSON.parse(r.depText), r)
  return pruefeDep(JSON.stringify(dep), { aesSchluessel: r.aes, schluessel: r.schluessel, qrCodes: r.qr, ...extra })
}

function mitBefund(ergebnis, muster) {
  assert.equal(ergebnis.gueltig, false, 'muss abgelehnt werden')
  assert.ok(ergebnis.befunde.some((b) => muster.test(b.text)),
    `Befund ${muster} erwartet, erhalten: ${ergebnis.befunde.map((b) => b.text).join(' | ')}`)
}

function nutzdatenAendern(jws, aenderung) {
  const [kopf, nutz, sig] = jws.split('.')
  const neu = aenderung(Buffer.from(nutz, 'base64url').toString('utf8'))
  return `${kopf}.${Buffer.from(neu).toString('base64url')}.${sig}`
}

const belege = (dep) => dep['Belege-Gruppe'][0]['Belege-kompakt']

function pruefeKasse(kasse, extra = {}) {
  const schluessel = kasse.oeffentlich ? ladeSchluesselzuordnung(kasse.schluesselDatei()) : undefined
  return pruefeDep(kasse.dep(), { aesSchluessel: kasse.aes, schluessel, qrCodes: kasse.qrCodes(), ...extra })
}

// ---------------------------------------------------------------- gültige Referenzen

for (const name of SZENARIEN) {
  test(`BMF-Referenz ${name} ist gültig`, () => {
    const e = pruefeReferenz(name)
    assert.deepEqual(e.befunde, [])
    assert.equal(e.gueltig, true)
    const s = e.statistik
    assert.equal(s.signiert + s.ausfall, s.belege)
    assert.ok(s.ausfall > 0 && s.sammelbelege > 0 && s.storno > 0 && s.training > 0 && s.nullbelege > 0)
  })
}

test('AES-Prüfwert und Betragsformat', () => {
  assert.equal(aesPruefwert('WQRtiiya3hYh/Uz44Bv3x8ETl1nrH6nCdErn69g5/lU='), 'omRR')
  assert.equal(betragInCent('-0,05'), -5n)
  assert.equal(betragInCent('1234,56'), 123456n)
  for (const falsch of ['1,2', '01,00', '1.00', '+1,00', '-', '']) assert.equal(betragInCent(falsch), null)
})

// ---------------------------------------------------------------- fehlerhafte BMF-Kopien

test('verfälschter Betrag: Signatur, Kette und Zähler schlagen an', () => {
  const e = pruefeReferenz('offen-szenario-1', (dep) => {
    const liste = belege(dep)
    const i = liste.findIndex((j) => !/_0,00_0,00_0,00_0,00_0,00_/.test(Buffer.from(j.split('.')[1], 'base64url').toString()) &&
      Buffer.from(j.split('.')[2], 'base64url').toString() !== AUSFALL_WERT)
    liste[i] = nutzdatenAendern(liste[i], (p) => p.replace(/_R1-AT100_([^_]+)_([^_]+)_([^_]+)_([^_]+)_/, '_R1-AT100_$1_$2_$3_9999,99_'))
    return dep
  })
  mitBefund(e, /ES256-Signatur ungültig/)
  mitBefund(e, /Verkettungswert/)
  mitBefund(e, /QR-Nutzdaten/)
})

test('entfernter Beleg bricht die Kette', () => {
  mitBefund(pruefeReferenz('geschlossen-szenario-1', (dep) => { belege(dep).splice(10, 1); return dep },
    { qrCodes: undefined }), /Verkettungswert/)
})

test('vertauschte Belege werden erkannt', () => {
  const e = pruefeReferenz('geschlossen-szenario-2', (dep) => {
    const l = belege(dep);
    [l[3], l[4]] = [l[4], l[3]]
    return dep
  }, { qrCodes: undefined })
  mitBefund(e, /Verkettungswert/)
  mitBefund(e, /Belegzeit liegt vor/)
})

test('falscher AES-Schlüssel: Umsatzzähler stimmt nicht', () => {
  const r = referenz('offen-szenario-2')
  mitBefund(pruefeDep(r.depText, { aesSchluessel: Buffer.alloc(32, 7), schluessel: r.schluessel }), /Umsatzzähler/)
})

test('fehlende öffentliche Schlüssel: Signaturen nicht prüfbar', () => {
  const r = referenz('geschlossen-szenario-1')
  mitBefund(pruefeDep(r.depText, { aesSchluessel: r.aes }), /Kein öffentlicher Schlüssel/)
})

test('Ausfallwert durch Demosignatur ersetzt wird abgelehnt', () => {
  for (const ersatz of ['Sicherheitseinrichtung ausgefalle', 'Demosignatur']) {
    const e = pruefeReferenz('offen-szenario-1', (dep) => {
      const l = belege(dep)
      const i = l.findIndex((j) => Buffer.from(j.split('.')[2], 'base64url').toString() === AUSFALL_WERT)
      l[i] = `${l[i].split('.').slice(0, 2).join('.')}.${Buffer.from(ersatz).toString('base64url')}`
      return dep
    }, { qrCodes: undefined })
    mitBefund(e, /Signatur hat \d+ statt 64 Byte/)
  }
})

test('QR-Datei: abweichender Inhalt und falsche Anzahl', () => {
  const r = referenz('offen-szenario-1')
  const qr = [...r.qr]
  qr[7] = qr[7].replace(/_[^_]+$/, '_AAAA')
  mitBefund(pruefeDep(r.depText, { aesSchluessel: r.aes, schluessel: r.schluessel, qrCodes: qr }), /QR-Nutzdaten stimmen nicht/)
  mitBefund(pruefeDep(r.depText, { aesSchluessel: r.aes, schluessel: r.schluessel, qrCodes: r.qr.slice(1) }), /QR-Datei enthält/)
})

test('Strukturfehler werden abgelehnt', () => {
  const r = referenz('offen-szenario-1')
  const opt = { aesSchluessel: r.aes, schluessel: r.schluessel }
  const dep = JSON.parse(r.depText)
  const faelle = [
    ['kein JSON', '{"Belege-Gruppe": [', /kein gültiges JSON/],
    ['leere Gruppen', '{"Belege-Gruppe": []}', /fehlt oder ist leer/],
    ['Zusatzfeld', JSON.stringify({ ...dep, Kasse: 'x' }), /Unbekannte Felder/],
    ['Gruppenfeld fehlt', JSON.stringify({ 'Belege-Gruppe': [{ ...dep['Belege-Gruppe'][0], Zertifizierungsstellen: undefined }] }), /Zertifizierungsstellen/],
    ['falscher Header', JSON.stringify({ 'Belege-Gruppe': [{ ...dep['Belege-Gruppe'][0], 'Belege-kompakt': belege(dep).map((j) => j.replace(/^[^.]+/, 'eyJhbGciOiJSUzI1NiJ9')) }] }), /JWS-Header/],
    ['unlesbares Zertifikat', JSON.stringify({ 'Belege-Gruppe': [{ ...dep['Belege-Gruppe'][0], Signaturzertifikat: 'AAAA' }] }), /Signaturzertifikat nicht lesbar/],
  ]
  for (const [, text, muster] of faelle) mitBefund(pruefeDep(text, opt), muster)
})

// ---------------------------------------------------------------- eigene Testkette

function vollstaendigeKette(optionen) {
  const k = new TestKasse(optionen)
  k.beleg('start')
  k.beleg('standard', [450, 890, 120, 50, 199]) // 199 Cent im besonderen Satz (4,9 %)
  k.beleg('standard', [-200, 0, 0, 0, 0]) // Retoure mit negativem Betrag
  k.beleg('training', [999, 0, 0, 0, 0])
  k.beleg('storno', [-450, 0, 0, 0, 0])
  k.beleg('null') // Monatsbeleg
  k.beleg('standard', [300, 0, 0, 0, 0], { ausfall: true })
  k.beleg('storno', [-300, 0, 0, 0, 0], { ausfall: true })
  k.beleg('null') // signierter Sammelbeleg nach Ausfall
  k.beleg('standard', [0, 0, 0, 0, 490])
  k.beleg('null') // Jahresbeleg
  return k
}

test('eigene Kette mit allen Belegarten und 4,9 % ist gültig', () => {
  const k = vollstaendigeKette()
  const e = pruefeKasse(k)
  assert.deepEqual(e.befunde, [])
  assert.equal(e.statistik.umsatzzaehlerCent, String(k.zaehler))
  assert.equal(e.statistik.umsatzzaehlerCent, '1549')
  assert.equal(e.statistik.betragssummenCent['Betrag-Satz-Besonders'], '689')
  assert.equal(e.statistik.sammelbelege, 1)
  assert.equal(e.statistik.ausfall, 2)
})

test('5-Byte-Umsatzzähler und negative Zählerstände', () => {
  const k = new TestKasse({ laenge: 5 })
  k.beleg('start')
  k.beleg('standard', [-1234, 0, 0, 0, 0])
  k.beleg('null')
  const e = pruefeKasse(k)
  assert.deepEqual(e.befunde, [])
  assert.equal(e.statistik.umsatzzaehlerCent, '-1234')
})

test('Ausfall ohne anschließenden signierten Sammelbeleg wird abgelehnt', () => {
  const k = new TestKasse()
  k.beleg('start')
  k.beleg('standard', [100, 0, 0, 0, 0], { ausfall: true })
  k.beleg('standard', [100, 0, 0, 0, 0])
  mitBefund(pruefeKasse(k), /signierte Sammelbeleg/)
})

test('Nullbeleg und Startbeleg ohne Signatur werden abgelehnt', () => {
  const k = new TestKasse()
  k.beleg('start')
  k.beleg('null', undefined, { ausfall: true })
  mitBefund(pruefeKasse(k), /Nullbeleg ohne Signatur/)
  const s = new TestKasse()
  s.beleg('start', undefined, { ausfall: true })
  mitBefund(pruefeKasse(s), /Startbeleg muss signiert sein/)
})

test('Ausfall am Ende ist zulässig, aber als Hinweis gemeldet', () => {
  const k = new TestKasse()
  k.beleg('start')
  k.beleg('standard', [100, 0, 0, 0, 0], { ausfall: true })
  const e = pruefeKasse(k)
  assert.equal(e.gueltig, true)
  assert.ok(e.hinweise.some((h) => /Sammelbeleg steht noch aus/.test(h)))
})

test('Trainingsbeleg im Zähler bzw. nicht gezähltes Storno wird erkannt', () => {
  const t = new TestKasse()
  t.fehler.trainingZaehlt = true
  t.beleg('start')
  t.beleg('training', [500, 0, 0, 0, 0])
  t.beleg('null')
  mitBefund(pruefeKasse(t), /Umsatzzähler 500 Cent, erwartet 0 Cent/)
  const s = new TestKasse()
  s.fehler.stornoZaehltNicht = true
  s.beleg('start')
  s.beleg('standard', [500, 0, 0, 0, 0])
  s.beleg('storno', [-500, 0, 0, 0, 0])
  s.beleg('null')
  mitBefund(pruefeKasse(s), /Umsatzzähler 500 Cent, erwartet 0 Cent/)
})

test('fehlender Startbeleg, doppelte Belegnummer, falsche Startverkettung', () => {
  const k = new TestKasse()
  k.beleg('standard', [100, 0, 0, 0, 0])
  k.beleg('null')
  mitBefund(pruefeKasse(k), /kein Startbeleg/)
  // Als DEP-Ausschnitt ist dieselbe Kette prüfbar.
  assert.deepEqual(pruefeKasse(k, { auszug: true }).befunde, [])

  const d = new TestKasse()
  d.beleg('start')
  d.beleg('standard', [100, 0, 0, 0, 0], { belegnummer: '7' })
  d.beleg('standard', [100, 0, 0, 0, 0], { belegnummer: '7' })
  mitBefund(pruefeKasse(d), /mehrfach verwendet/)

  const v = new TestKasse()
  v.beleg('start', undefined, { verkettung: 'AAAAAAAAAAA=' })
  mitBefund(pruefeKasse(v), /nicht mit der Kassen-ID verkettet/)
})

test('Seriennummerformat passend zum System', () => {
  const offen = new TestKasse({ zda: 'AT1', seriennummer: 'U:ATU12345678-K1' })
  offen.beleg('start')
  mitBefund(pruefeKasse(offen), /hexadezimal/)
  const geschlossen = new TestKasse({ zda: 'AT0', seriennummer: '1a2b3c' })
  geschlossen.beleg('start')
  mitBefund(pruefeKasse(geschlossen), /Ordnungsbegriff/)
})

test('Zertifikatsgruppen mit Zertifizierungsstelle (OpenSSL)', { skip: !opensslVerfuegbar() && 'openssl nicht installiert' }, () => {
  const a = erzeugeZertifikate('1a2b3c4d')
  const b = erzeugeZertifikate('5e6f7081')
  const k = new TestKasse({ zda: 'AT1', seriennummer: '1a2b3c4d', privaterSchluessel: a.privaterSchluessel,
    zertifikat: a.zertifikat, zertifizierungsstellen: [a.ca] })
  k.beleg('start')
  k.beleg('standard', [100, 0, 0, 0, 0])
  k.wechsleEinheit({ privaterSchluessel: b.privaterSchluessel, zertifikat: b.zertifikat, seriennummer: '5e6f7081',
    zertifizierungsstellen: [b.ca] })
  k.beleg('standard', [200, 0, 0, 0, 0])
  k.beleg('null')
  const gut = pruefeDep(k.dep(), { aesSchluessel: k.aes, qrCodes: k.qrCodes() })
  assert.deepEqual(gut.befunde, [])
  assert.equal(gut.statistik.gruppen, 2)
  assert.equal(gut.statistik.signiert, 4)

  const dep = k.depObjekt()
  dep['Belege-Gruppe'][0].Zertifizierungsstellen = [b.ca]
  mitBefund(pruefeDep(JSON.stringify(dep), { aesSchluessel: k.aes }), /nicht von der ersten Zertifizierungsstelle/)

  const vertauscht = k.depObjekt()
  vertauscht['Belege-Gruppe'][1].Signaturzertifikat = a.zertifikat
  const e = pruefeDep(JSON.stringify(vertauscht), { aesSchluessel: k.aes })
  mitBefund(e, /passt nicht zum Gruppenzertifikat/)
  mitBefund(e, /ES256-Signatur ungültig/)
})

// ---------------------------------------------------------------- Kommandozeile

function cli(args) {
  return spawnSync(process.execPath, [CLI, ...args], { encoding: 'utf8' })
}

test('CLI: Exitcodes 0, 1, 2, 3', () => {
  const ref = (f) => join(REFERENZ, 'offen-szenario-1', f)
  const basis = ['--dep', ref('dep-export.json'), '--aes-schluessel', ref('test-aes-schluessel.txt'),
    '--schluessel', ref('oeffentliche-schluessel.json'), '--qr', ref('qr-code-rep.json')]
  const ok = cli(basis)
  assert.equal(ok.status, EXIT.GUELTIG, ok.stdout + ok.stderr)
  assert.match(ok.stdout, /Ergebnis: GÜLTIG/)
  assert.match(ok.stdout, /AES-Prüfwert: omRR/)

  const json = cli([...basis, '--json'])
  assert.equal(json.status, 0)
  assert.equal(JSON.parse(json.stdout).gueltig, true)

  const dir = mkdtempSync(join(tmpdir(), 'rksv-cli-'))
  try {
    const dep = JSON.parse(readFileSync(ref('dep-export.json'), 'utf8'))
    belege(dep).splice(3, 1)
    const kaputt = join(dir, 'dep-kaputt.json')
    writeFileSync(kaputt, JSON.stringify(dep))
    const abgelehnt = cli(['--dep', kaputt, '--aes-schluessel', ref('test-aes-schluessel.txt'),
      '--schluessel', ref('oeffentliche-schluessel.json')])
    assert.equal(abgelehnt.status, EXIT.ABGELEHNT)
    assert.match(abgelehnt.stdout, /Ergebnis: ABGELEHNT/)

    assert.equal(cli(['--dep', ref('dep-export.json')]).status, EXIT.AUFRUFFEHLER)
    assert.equal(cli(['--unbekannt']).status, EXIT.AUFRUFFEHLER)
    assert.equal(cli(['--hilfe']).status, EXIT.GUELTIG)
    assert.equal(cli(['--dep', join(dir, 'fehlt.json'), '--aes-schluessel', ref('test-aes-schluessel.txt')]).status, EXIT.EINGABEFEHLER)
    const kurz = join(dir, 'aes.txt')
    writeFileSync(kurz, 'AAAA')
    assert.equal(cli(['--dep', ref('dep-export.json'), '--aes-schluessel', kurz]).status, EXIT.EINGABEFEHLER)
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
})
