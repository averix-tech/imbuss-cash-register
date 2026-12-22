#!/usr/bin/env python3
"""Gerenderter Layouttest für Wiederaufnahme und Sicherungshinweise.

Baut eine temporäre Prüfseite mit Vite, rendert die echten Vue-Komponenten
(RegisterScreen, OperationsDialog mit RecoveryPanel) in Headless-Chromium,
bedient sie wie am Touchscreen (Tipp auf den Punkt, den die Ansicht dort
tatsächlich zeigt) und prüft die gemessenen Trefferflächen:

* blocked-full und blocked-control bei 940 × 640: zehn Bestellpositionen,
  Speicher voll beim Buchen oder Schreiben des Kontrollstands. „Erneut prüfen“
  liegt vollständig in der Ansicht, ein Tipp trifft die Schaltfläche und führt
  zum wiedererkannten Verkauf; danach ist „Neue Bestellung“ antippbar.
* recovered-{plain,outage} bei 940 × 640, 1024 × 720 und 1366 × 768: nach dem
  Neustart wiedererkannter Verkauf mit und ohne Signaturausfall. „Neue
  Bestellung“ ist ohne Scrollen sichtbar und antippbar, Beleg, Küchenbon und
  Hinweise sind im begrenzten Hinweisbereich erreichbar; ein Tipp auf „Kopie“
  öffnet die Belegansicht, ein Tipp auf „Neue Bestellung“ gibt die Kasse frei.
* backup-full 940 × 640: Sicherungsprüfung scheitert mit der echten
  FULL-Meldung. Die Anzeige verlangt lokalen Speicher freizugeben und dieselbe
  Datei erneut zu prüfen; die Schaltfläche dafür ist antippbar.

Aufruf im Projektverzeichnis (kein Netz nötig, nur 127.0.0.1):

    python3 tests/desktop/recovery-layout.py [--screenshot-dir /tmp/ordner]

Benötigt Node mit installierten Projektabhängigkeiten und Chromium
(Umgebungsvariable CHROMIUM oder chromium/chromium-browser/google-chrome im PATH).
Mit --screenshot-dir werden PNG-Bilder der Ansichten vor der Bedienung abgelegt.
"""
import argparse
import functools
import html
import http.server
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

def rust_message(module, name):
    source = (ROOT / "src-tauri/src" / module).read_text()
    match = re.search(rf'pub const {name}: &str =\s*(".*?");', source)
    if not match:
        raise RuntimeError(f"Fehlende Fehlermeldung {name} in {module}")
    return json.loads(match[1])


CHECKOUT_FULL = rust_message("checkout.rs", "FULL")
CONTROL_FULL = rust_message("checkout/control.rs", "CONTROL_FULL")
BACKUP_FULL = rust_message("backup/protected.rs", "FULL")

SIZES = {"940": (940, 640), "1024": (1024, 720), "1366": (1366, 768)}
VIEWS = {"blocked-control": SIZES["940"], "blocked-full": SIZES["940"], "backup-full": SIZES["940"]}
for variant in ("plain", "outage"):
    for key, size in SIZES.items():
        VIEWS[f"recovered-{variant}-{key}"] = size

MAIN_TS = r"""
import { createApp, h } from 'vue'
import RegisterScreen from '@root/app/components/RegisterScreen.vue'
import OperationsDialog from '@root/app/components/operations/OperationsDialog.vue'
import { createSaleRequest, createSaleResult } from '@root/app/domain/register'

const params = new URLSearchParams(location.search)
const view = params.get('view') ?? 'blocked-full'
const shot = params.has('shot')
const FULL = view === 'blocked-control' ? __CONTROL_FULL__ : __CHECKOUT_FULL__
const BACKUP_FULL = __BACKUP_FULL__
const out = document.getElementById('result')!
const report = (data: unknown) => { out.textContent = JSON.stringify(data) }
const fail = (error: unknown) => report({ error: String(error instanceof Error ? error.stack ?? error.message : error) })
// Ohne requestAnimationFrame: Headless-Chromium mit virtueller Zeit liefert Frames nicht zuverlässig.
const sleep = (ms: number) => new Promise(resolve => setTimeout(resolve, ms))
const fontsReady = () => Promise.race([document.fonts.ready, sleep(3000)])
const $ = <T extends Element = HTMLElement>(selector: string) => document.querySelector<T>(selector)
const rect = (el: Element) => { const r = el.getBoundingClientRect(); return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height } }

async function until(check: () => unknown, what: string) {
  for (let i = 0; i < 400; i++) {
    if (check()) return
    await sleep(25)
  }
  throw new Error('Nicht erreicht: ' + what)
}

/** Sichtbare Trefferfläche: liegt in der Ansicht und ein Tipp auf die Mitte trifft das Element selbst. */
function target(selector: string, name: string) {
  const el = $(selector)
  if (!el) return { name, exists: false }
  const box = rect(el)
  const x = box.left + box.width / 2
  const y = box.top + box.height / 2
  const hit = x >= 0 && y >= 0 && x < innerWidth && y < innerHeight ? document.elementFromPoint(x, y) : null
  return {
    name, exists: true, box,
    inViewport: box.top >= -0.5 && box.left >= -0.5 && box.bottom <= innerHeight + 0.5 && box.right <= innerWidth + 0.5,
    hitsOwn: !!hit && el.contains(hit),
    text: (el.textContent ?? '').replace(/\s+/g, ' ').trim(),
  }
}

/** Tipp auf den Punkt, den die Ansicht an der Mitte des Elements zeigt. */
function tap(selector: string) {
  const el = $(selector)
  if (!el) throw new Error('Fehlt: ' + selector)
  const box = el.getBoundingClientRect()
  const hit = document.elementFromPoint(box.left + box.width / 2, box.top + box.height / 2) as HTMLElement | null
  if (!hit || !el.contains(hit)) throw new Error('Tipp auf ' + selector + ' trifft ' + (hit?.className || 'nichts'))
  hit.click()
}

/** Scrollt nur den eigenen Bereich, nie die fest positionierte Kasse. */
async function reveal(selector: string, name: string) {
  $(selector)?.scrollIntoView({ block: 'nearest' })
  await sleep(60)
  return target(selector, name)
}

const noop = async () => { throw new Error('Layouttest') }
const lines = (count: number) => Array.from({ length: count }, (_, i) => ({
  productId: 'p' + i, name: ['Käsekrainer', 'Bosna', 'Dürüm', 'Pommes', 'Almdudler'][i % 5]!, quantity: 1 + (i % 2),
  unitPriceCents: 390 + 10 * i, lineId: 'l' + i, extras: [], note: '', vatRate: 10,
}))

function ledger(extra: Record<string, unknown> = {}) {
  return {
    reserve: async (request: { requestId: string }) => request.requestId,
    confirmCard: noop, release: noop, park: noop, listParked: async () => [], discard: noop,
    listSales: async () => ({ sales: [], hasMore: false }), reverse: noop, confirmRefund: noop,
    ...extra,
  }
}

function receipts(request: ReturnType<typeof createSaleRequest>, saleId: number) {
  return async () => ({
    ...request, ...createSaleResult(request, saleId), createdAt: '2026-12-19T11:30:00Z',
    business: { name: 'Imbuss Hauptplatz', address: 'Hauptplatz 1, 1010 Wien', registerId: 'DEMO-1' },
    isReversal: false, isReversed: false, reversalReason: null, reversedBySaleId: null,
  })
}

async function measureRecovered(phase: string) {
  await until(() => $('.recovery-help'), 'Bedienhilfe nach Neustart')
  await until(() => !$('.tap-shield'), 'Berührungsschutz')
  await fontsReady()
  await sleep(200)
  const workspace = $('.workspace')!
  const result: Record<string, unknown> = {
    phase,
    viewport: { width: innerWidth, height: innerHeight },
    documentScrollHeight: document.documentElement.scrollHeight,
    outage: !!$('.fiscal-alert'),
    workspace: rect(workspace),
    // Ohne Scrollen: Hauptaktion steht fest im sichtbaren Bereich.
    newOrder: target('.checkout-actions > .checkout-button', 'Neue Bestellung'),
  }
  if (shot) return result
  result.notice = await reveal('.sale-notice', 'Verkaufshinweis')
  result.receipt = await reveal('.receipt-tools button:first-child', 'Kopie')
  result.kitchen = await reveal('.receipt-tools button:nth-child(2)', 'Küchenbon')
  result.help = await reveal('.recovery-help', 'Bedienhilfe')
  result.newOrderAfterScroll = target('.checkout-actions > .checkout-button', 'Neue Bestellung')
  const reachable = ['receipt', 'newOrderAfterScroll'].every(key => (result[key] as { hitsOwn?: boolean }).hitsOwn)
  if (!reachable) return result
  // Tatsächliche Bedienung: Kopie öffnen und schließen, dann neue Bestellung.
  await reveal('.receipt-tools button:first-child', 'Kopie')
  tap('.receipt-tools button:first-child')
  await until(() => $('.receipt-dialog'), 'Belegansicht')
  result.receiptOpened = true
  ;($('.receipt-icon-button') as HTMLButtonElement).click()
  await until(() => !$('.receipt-dialog') && !$('.tap-shield'), 'Belegansicht geschlossen')
  tap('.checkout-actions > .checkout-button')
  await sleep(100)
  result.afterTap = ($('.checkout-actions > .checkout-button')?.textContent ?? '').replace(/\s+/g, ' ').trim()
  result.unlocked = !$('.empty-state--locked')
  return result
}

async function blocked() {
  let request: ReturnType<typeof createSaleRequest> | undefined
  let checks = 0
  const recoverCheckout = async () => (checks++ === 0 || !request ? null : { request, result: createSaleResult(request, 128) })
  const saveSale = async (sent: ReturnType<typeof createSaleRequest>) => { request = sent; throw FULL }
  const storage = ledger({ getReceipt: async (id: number) => receipts(request!, id)() })
  createApp({ render: () => h(RegisterScreen, { storage, saveSale, recoverCheckout }) }).mount('#app')
  await until(() => document.querySelectorAll('.product-button:not(:disabled)').length >= 10, 'Sortiment')
  for (const button of [...document.querySelectorAll<HTMLButtonElement>('.product-button')].slice(0, 10)) button.click()
  await sleep(50)
  ;($('.checkout-button') as HTMLButtonElement).click()
  await until(() => $('.quick-button'), 'Zahlungsdialog')
  ;($('.quick-button') as HTMLButtonElement).click()
  await sleep(50)
  ;($('.confirm-button') as HTMLButtonElement).click()
  await until(() => $('.settle'), 'Abschlussdialog')
  await sleep(500)
  ;($('.settle') as HTMLButtonElement).click()
  await until(() => $('.storage-screen [role="alertdialog"]'), 'Sperrbildschirm')
  await until(() => !$('.tap-shield'), 'Berührungsschutz')
  await fontsReady()
  await sleep(200)
  const result: Record<string, unknown> = {
    viewport: { width: innerWidth, height: innerHeight },
    documentScrollHeight: document.documentElement.scrollHeight,
    message: ($('#hint')?.textContent ?? '').trim(),
    positions: ($('.held-order dd')?.textContent ?? '').split(' · ').length,
    card: rect($('.storage-screen [role="alertdialog"]')!),
    retry: target('.storage-screen .retry', 'Erneut prüfen'),
  }
  // Unerreichbare Schaltfläche: als Befund melden statt weiter zu bedienen.
  if (shot || !(result.retry as { hitsOwn?: boolean }).hitsOwn) return result
  tap('.storage-screen .retry')
  result.recovered = await measureRecovered('nach Erneut prüfen')
  return result
}

async function recovered(outage: boolean) {
  const request = createSaleRequest(lines(4), 'neustart')
  const fiscal = {
    status: async () => ({
      mode: 'production', registerId: 'DEMO-1', startReceipt: { kind: 'start' }, due: { monthly: null, annual: null },
      outage: outage ? { since: '2026-12-19T09:00:00.000Z', reason: 'Signaturkarte nicht erreichbar', unsignedReceipts: 3, detected: true } : null,
    }),
  }
  const operations = {
    fiscal, getShift: async () => ({ shiftId: 1 }), listShifts: async () => [],
    openShift: noop, cashMovement: noop, closeShift: noop, dailyReport: noop, exportCsv: noop,
  }
  const storage = ledger({ operations, getReceipt: receipts(request, 128) })
  const recoverCheckout = async () => ({ request, result: createSaleResult(request, 128) })
  createApp({ render: () => h(RegisterScreen, { storage, saveSale: noop, recoverCheckout }) }).mount('#app')
  if (outage) await until(() => $('.sale-fiscal'), 'Signaturausfall beim Verkauf')
  return measureRecovered('nach Neustart')
}

async function backup() {
  const recovery = {
    exportProtected: async () => { throw BACKUP_FULL },
    inspectProtected: async () => { throw BACKUP_FULL },
    restoreProtected: async () => { throw BACKUP_FULL },
  }
  const storage = {
    recovery, getShift: async () => null, listShifts: async () => [],
    openShift: noop, cashMovement: noop, closeShift: noop, dailyReport: noop, exportCsv: noop,
  }
  createApp({ render: () => h('div', { class: 'register-screen' }, h(OperationsDialog, { storage, initialTab: 'backup' })) }).mount('#app')
  await until(() => $('.inspect-path'), 'Datensicherung')
  const fill = (selector: string, value: string) => {
    const input = $<HTMLInputElement>(selector)!
    input.value = value
    input.dispatchEvent(new Event('input'))
  }
  fill('.inspect-path', '/media/USB/kasse-2026-12-19.imbuss')
  fill('.inspect-password', 'Beispiel-Passwort-1')
  await sleep(50)
  ;($('.inspect-button') as HTMLButtonElement).click()
  await until(() => $('.inspect-error'), 'Fehlerhinweis')
  await fontsReady()
  await sleep(300)
  const error = $('.inspect-error')!
  const result: Record<string, unknown> = {
    viewport: { width: innerWidth, height: innerHeight },
    text: (error.textContent ?? '').replace(/\s+/g, ' ').trim(),
    path: $<HTMLInputElement>('.inspect-path')!.value,
  }
  result.retry = await reveal('.retry-same-file', 'Dieselbe Datei erneut prüfen')
  if (shot || !(result.retry as { hitsOwn?: boolean }).hitsOwn) return result
  tap('.retry-same-file')
  await sleep(50)
  result.focusPassword = document.activeElement?.classList.contains('inspect-password') ?? false
  return result
}

const run = view.startsWith('blocked-') ? blocked()
  : view === 'backup-full' ? backup()
    : recovered(view.startsWith('recovered-outage'))
run.then(report, fail)
"""

INDEX_HTML = """<!doctype html>
<html lang="de-AT"><head><meta charset="utf-8"><title>Layouttest Wiederaufnahme</title>
</head>
<body><pre id="result" hidden></pre><div id="app"></div><script type="module" src="/main.ts"></script></body></html>
"""

VITE_CONFIG = """
import vue from '{root}/node_modules/@vitejs/plugin-vue/dist/index.mjs'
export default {{
  root: {tmp},
  logLevel: 'warn',
  cacheDir: {cache},
  publicDir: '{root}/public',
  plugins: [vue()],
  resolve: {{ alias: [
    {{ find: '@root', replacement: {root_json} }},
    {{ find: /^vue$/, replacement: '{root}/node_modules/vue/dist/vue.esm-bundler.js' }},
  ] }},
  build: {{ outDir: {out}, emptyOutDir: true, minify: false, reportCompressedSize: false }},
}}
"""

FAILURES = []
NO_SANDBOX = [os.environ.get("CHROMIUM_NO_SANDBOX") == "1"]
MIN_TOUCH = 44


def check(condition, message):
    if not condition:
        FAILURES.append(message)


def find_chromium():
    for candidate in (os.environ.get("CHROMIUM"), "chromium", "chromium-browser", "google-chrome"):
        if candidate and shutil.which(candidate):
            return shutil.which(candidate)
    sys.exit("FEHLER: Chromium nicht gefunden. CHROMIUM=/pfad/zu/chromium setzen.")


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *args):
        pass


def chromium_args(binary, profile, size, extra):
    args = [binary, "--headless=new", "--disable-gpu", "--no-first-run", "--hide-scrollbars",
            "--force-device-scale-factor=1", f"--user-data-dir={profile}",
            f"--window-size={size[0]},{size[1]}", "--virtual-time-budget=30000", *extra]
    if NO_SANDBOX[0]:
        # Nur für die lokale Prüfseite auf 127.0.0.1, wenn die Umgebung keinen Sandbox-Namensraum erlaubt.
        args.append("--no-sandbox")
    return args


def run_chromium(binary, profile, size, extra):
    output = subprocess.run(chromium_args(binary, profile, size, extra), capture_output=True, text=True, timeout=180)
    if output.returncode != 0 and not NO_SANDBOX[0] and "sandbox" in output.stderr.lower():
        print("Hinweis: Chromium-Sandbox nicht verfügbar, Prüfseite läuft mit --no-sandbox.", flush=True)
        NO_SANDBOX[0] = True
        output = subprocess.run(chromium_args(binary, profile, size, extra), capture_output=True, text=True, timeout=180)
    return output


WINDOW_EXTRA = [0, 0]


def window_size(size):
    """Fenstergröße, die bei diesem Chromium genau die gewünschte Ansicht ergibt."""
    return size[0] + WINDOW_EXTRA[0], size[1] + WINDOW_EXTRA[1]


def render(binary, profile, url, size):
    data = render_once(binary, profile, url, window_size(size))
    viewport = data["viewport"]
    if (viewport["width"], viewport["height"]) != tuple(size):
        # Neuere Headless-Versionen ziehen Fensterränder ab: einmal kalibrieren.
        WINDOW_EXTRA[0] += size[0] - viewport["width"]
        WINDOW_EXTRA[1] += size[1] - viewport["height"]
        data = render_once(binary, profile, url, window_size(size))
    return data


def render_once(binary, profile, url, size):
    output = run_chromium(binary, profile, size, ["--dump-dom", url])
    match = re.search(r'<pre id="result" hidden="">(.*?)</pre>', output.stdout, re.S)
    if not match or not match.group(1).strip():
        raise RuntimeError(f"Keine Messung für {url}\n{output.stderr[-2000:]}")
    data = json.loads(html.unescape(match.group(1)))
    if "error" in data:
        raise RuntimeError(f"Fehler in {url}: {data['error']}")
    return data


def screenshot(binary, profile, url, size, path):
    output = run_chromium(binary, profile, size, [f"--screenshot={path}", url])
    if output.returncode != 0 or not Path(path).exists():
        raise RuntimeError(f"Bildschirmfoto fehlgeschlagen: {output.stderr[-1000:]}")


def check_target(view, item, touch=True):
    name = item.get("name", "?")
    if not item.get("exists"):
        FAILURES.append(f"{view}: „{name}“ fehlt")
        return
    box = item["box"]
    check(item["inViewport"], f"{view}: „{name}“ liegt bei y={box['top']:.0f}–{box['bottom']:.0f} außerhalb der Ansicht")
    check(item["hitsOwn"], f"{view}: Tipp auf „{name}“ trifft ein anderes Element")
    if touch:
        check(box["height"] >= MIN_TOUCH, f"{view}: „{name}“ nur {box['height']:.0f} px hoch")


def check_viewport(view, data, size):
    check(data["viewport"] == {"width": size[0], "height": size[1]}, f"{view}: Ansicht {data['viewport']} statt {size}")
    check(data["documentScrollHeight"] <= size[1] + 1,
          f"{view}: Seite ragt {data['documentScrollHeight'] - size[1]:.0f} px über die Ansicht")


def check_recovered(view, data, size, outage):
    check_viewport(view, data, size)
    check(data["outage"] == outage, f"{view}: Signaturausfall-Anzeige {'fehlt' if outage else 'unerwartet'}")
    check_target(view, data["newOrder"])
    check("Neue Bestellung" in data["newOrder"].get("text", ""), f"{view}: Hauptaktion zeigt „{data['newOrder'].get('text')}“")
    if "receipt" in data:
        check_target(view, data["receipt"])
        check_target(view, data["kitchen"])
        check_target(view, data["notice"], touch=False)
        check_target(view, data["help"], touch=False)
        check_target(view, data["newOrderAfterScroll"])
        reachable = data["receipt"].get("hitsOwn") and data["newOrderAfterScroll"].get("hitsOwn")
        check(not reachable or data.get("receiptOpened"), f"{view}: Tipp auf „Kopie“ öffnet keine Belegansicht")
        check(not reachable or "Neue Bestellung" not in data.get("afterTap", ""), f"{view}: Tipp auf „Neue Bestellung“ gibt die Kasse nicht frei")
        check(not reachable or data.get("unlocked"), f"{view}: Kasse bleibt nach „Neue Bestellung“ gesperrt")


def check_blocked(view, data, size):
    check_viewport(view, data, size)
    check(data["message"] == (CONTROL_FULL if view == "blocked-control" else CHECKOUT_FULL), f"{view}: Meldung ist nicht die echte FULL-Meldung: {data['message'][:60]}…")
    check(data["positions"] == 10, f"{view}: {data['positions']} statt 10 Positionen im Abgleich")
    check(data["card"]["bottom"] <= size[1] + 0.5, f"{view}: Sperrdialog endet bei y={data['card']['bottom']:.0f}")
    check_target(view, data["retry"])
    if "recovered" in data:
        check_recovered(f"{view} → Neustart", data["recovered"], size, outage=False)


def check_backup(view, data, size):
    check(data["viewport"] == {"width": size[0], "height": size[1]}, f"{view}: Ansicht {data['viewport']} statt {size}")
    text = data["text"]
    check("Auf dieser Kasse ist zu wenig Speicherplatz frei" in text, f"{view}: Hinweis auf lokalen Speicher fehlt: {text[:80]}")
    check("dieselbe Datei mit Passwort erneut prüfen" in text, f"{view}: Aufforderung zur erneuten Prüfung derselben Datei fehlt")
    check("anderes Ziel" not in text and "erneut erstellen" not in text, f"{view}: irreführende Exportanleitung bei der Prüfung")
    check(data["path"] == "/media/USB/kasse-2026-12-19.imbuss", f"{view}: Pfad der Sicherung ging verloren")
    check_target(view, data["retry"])
    if "focusPassword" in data:
        check(data["focusPassword"], f"{view}: „Dieselbe Datei erneut prüfen“ führt nicht zur Passworteingabe")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--screenshot-dir", type=Path)
    args = parser.parse_args()

    chromium = find_chromium()
    node = shutil.which("node") or sys.exit("FEHLER: node fehlt.")
    vite = ROOT / "node_modules/vite/bin/vite.js"
    if not vite.exists():
        sys.exit("FEHLER: Projektabhängigkeiten fehlen. Zuerst 'npm ci' ausführen.")

    with tempfile.TemporaryDirectory(prefix="recovery-layout-") as tmp_name:
        tmp = Path(tmp_name)
        (tmp / "index.html").write_text(INDEX_HTML)
        (tmp / "main.ts").write_text(MAIN_TS.replace("__CONTROL_FULL__", json.dumps(CONTROL_FULL))
                                     .replace("__CHECKOUT_FULL__", json.dumps(CHECKOUT_FULL))
                                     .replace("__BACKUP_FULL__", json.dumps(BACKUP_FULL)))
        (tmp / "vite.config.mjs").write_text(VITE_CONFIG.format(
            root=str(ROOT), root_json=json.dumps(str(ROOT)), tmp=json.dumps(str(tmp)),
            cache=json.dumps(str(tmp / "vite-cache")), out=json.dumps(str(tmp / "dist"))))
        build = subprocess.run([node, str(vite), "build", "--config", str(tmp / "vite.config.mjs")],
                               cwd=tmp, capture_output=True, text=True, timeout=300)
        if build.returncode != 0:
            sys.exit("FEHLER: Prüfseite lässt sich nicht bauen.\n" + build.stdout[-3000:] + build.stderr[-3000:])

        handler = functools.partial(QuietHandler, directory=str(tmp / "dist"))
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            base = f"http://127.0.0.1:{server.server_address[1]}/"
            for view, size in VIEWS.items():
                url = f"{base}?view={view}"
                data = render(chromium, tmp / f"profile-{view}", url, size)
                if view.startswith("blocked-"):
                    check_blocked(view, data, size)
                elif view == "backup-full":
                    check_backup(view, data, size)
                else:
                    check_recovered(view, data, size, outage="outage" in view)
                print(f"geprüft: {view} {size[0]}×{size[1]}", flush=True)
                if args.screenshot_dir:
                    args.screenshot_dir.mkdir(parents=True, exist_ok=True)
                    path = args.screenshot_dir / f"recovery-layout-{view}.png"
                    screenshot(chromium, tmp / f"shot-{view}", f"{url}&shot=1", size, path)
                    print(f"Bild: {path}", flush=True)
        finally:
            server.shutdown()
            server.server_close()

    if FAILURES:
        print("FEHLGESCHLAGEN:", *FAILURES, sep="\n  ", file=sys.stderr)
        sys.exit(1)
    print("Layouttest bestanden.")


if __name__ == "__main__":
    main()
