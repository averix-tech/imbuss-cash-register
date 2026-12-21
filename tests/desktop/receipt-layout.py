#!/usr/bin/env python3
"""Gerenderter Layouttest für Belege und Küchenbons im 80-mm-Format.

Baut eine temporäre Prüfseite mit Vite, rendert den echten ReceiptDialog in
Headless-Chromium und misst mit getBoundingClientRect und Text-Ranges, ob
irgendein Text über das Papier hinausragt. Geprüft werden zulässige lange
Eingaben ohne Leerzeichen (Betriebsname 80, Anschrift 160, Kassennummer 30
Zeichen) sowie lange Artikel-, Extra- und Hinweistexte:

* Bildschirmvorschau bei 1024 × 768 für Originalbeleg, Küchenbon und
  Küchenbon-Nachdruck.
* Die Druckansicht simuliert eine 80-mm-Rolle. Der Beleg muss in den
  72 mm breiten Druckbereich passen und innen je 4 mm Abstand halten.
* Druck in eine temporäre PDF-Datei über Chromium (--print-to-pdf) mit echtem
  Druckmedium. Es wird kein Druckauftrag an einen Drucker gesendet.

Aufruf im Projektverzeichnis (kein Netz nötig, nur 127.0.0.1):

    python3 tests/desktop/receipt-layout.py [--screenshot-dir /tmp/ordner]

Benötigt Node mit installierten Projektabhängigkeiten und Chromium
(Umgebungsvariable CHROMIUM oder chromium/chromium-browser/google-chrome im PATH).
"""
import argparse
import functools
import html
import http.server
import threading
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# Zulässige Höchstlängen aus dem Belegkopf-Formular, ohne Trennmöglichkeit.
LONG_NAME = ("WienerWuerstelstandSpezialitaetenManufakturAmHauptplatz" * 2)[:80]
LONG_ADDRESS = ("Hauptplatzpromenadenunterführungsdurchgang" * 4)[:150] + " 1010 Wien"
LONG_REGISTER = "KASSE-HAUPTPLATZ-NORDEINGANG-1"
LONG_ITEM = "KäsekrainermitDoppeltSenfundKetchupohneZwiebelGroßportionXXL"
LONG_EXTRA = "ExtraportionHausgemachteKnoblauchmayonnaiseMitKräutern"
LONG_NOTE = "BitteGanzBesondersKnusprigUndExtraScharfZubereitenDanke"
assert len(LONG_NAME) == 80 and len(LONG_ADDRESS) == 160 and len(LONG_REGISTER) == 30
PX_PER_MM = 96 / 25.4
ROLL_PX = 80 * PX_PER_MM
PRINT_PX = 72 * PX_PER_MM
PADDING_PX = 4 * PX_PER_MM

VIEWS = {
    "preview-original": (1024, 768),
    "preview-kitchen": (1024, 768),
    "preview-kitchen-copy": (1024, 768),
    "print-original": (1024, 768),
    "print-kitchen-copy": (1024, 768),
}

MAIN_TS = r"""
import { createApp, h } from 'vue'
import '@root/node_modules/@fontsource-variable/dm-sans/index.css'
import ReceiptDialog from '@root/app/components/receipts/ReceiptDialog.vue'

const params = new URLSearchParams(location.search)
const view = params.get('view') ?? 'preview-original'
const T = __TEXTS__
const out = document.getElementById('result')!
const report = (data: unknown) => { out.textContent = JSON.stringify(data) }
const fail = (error: unknown) => report({ error: String(error) })
const pause = () => new Promise(resolve => setTimeout(resolve, 100))
const fontsReady = () => Promise.race([document.fonts.ready, new Promise(resolve => setTimeout(resolve, 3000))])
const rect = (r: DOMRect) => ({ left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height })

const line = (lineId: string, name: string, extra: boolean) => ({
  lineId, productId: lineId, name, unitPriceCents: 650, quantity: 12,
  extras: extra ? [{ id: 'x-1', name: T.extra, priceCents: 100 }] : [],
  note: extra ? T.note : '', vatRate: 10, grossCents: 9000,
})
const sale = {
  employeeName: 'W'.repeat(40), saleId: 1234567, requestId: 'layout', createdAt: '2026-12-19T11:30:05.000Z',
  lines: [line('l-1', T.item, true), line('l-2', 'Cola 0,5 l', false)],
  note: T.note, discountCents: 0,
  payments: [{ method: 'cash', amountCents: 18000, tenderedCents: 20000, confirmed: true, changeCents: 2000 }],
  totalCents: 18000, changeCents: 2000,
  vatBreakdown: [{ vatRate: 10, grossCents: 18000, netCents: 16364, vatCents: 1636 }],
  isReversal: false, isReversed: false, reversalReason: null, reversedBySaleId: null,
}
const business = { name: T.name, address: T.address, registerId: T.register }
const mode = view.endsWith('kitchen-copy') ? 'kitchen-copy' : view.endsWith('kitchen') ? 'kitchen' : 'original'

/** Übernimmt die @media-print-Regeln als normale Regeln (Druckansicht ohne Drucker). */
function applyPrintRules(): number {
  let count = 0
  const css: string[] = []
  for (const sheet of [...document.styleSheets]) {
    for (const rule of [...sheet.cssRules]) {
      if (rule instanceof CSSMediaRule && rule.media.mediaText.includes('print')) {
        for (const inner of [...rule.cssRules]) {
          if (inner.constructor.name === 'CSSPageRule') continue
          css.push(inner.cssText)
          count++
        }
      }
    }
  }
  const style = document.createElement('style')
  style.textContent = css.join('\n')
  document.head.append(style)
  return count
}

/** Alle Textstücke mit ihren tatsächlich gerenderten Zeilenrechtecken. */
function textBoxes(root: Element) {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  const boxes: Array<{ text: string, rects: ReturnType<typeof rect>[] }> = []
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!node.textContent?.trim()) continue
    const range = document.createRange()
    range.selectNodeContents(node)
    boxes.push({ text: node.textContent.trim().slice(0, 60), rects: [...range.getClientRects()].map(rect) })
  }
  return boxes
}

async function measure() {
  for (let i = 0; i < 200 && !document.querySelector('.receipt-paper'); i++) await new Promise(r => setTimeout(r, 25))
  const paper = document.querySelector('.receipt-paper') as HTMLElement
  if (!paper) throw new Error('Beleg wurde nicht gerendert')
  if (view.startsWith('print')) {
    document.body.style.width = '80mm'
    document.body.style.margin = '0'
  }
  const printRules = view.startsWith('print') ? applyPrintRules() : 0
  await fontsReady()
  await pause()
  const style = getComputedStyle(paper)
  const outer = paper.getBoundingClientRect()
  const content = {
    left: outer.left + parseFloat(style.paddingLeft), right: outer.right - parseFloat(style.paddingRight),
  }
  const overflowing = [...paper.querySelectorAll('*')]
    .filter(el => el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).overflowX === 'visible' && el.clientWidth > 0)
    .map(el => `${el.tagName.toLowerCase()}.${[...el.classList].join('.')}: ${el.scrollWidth} > ${el.clientWidth}`)
  const dialog = document.querySelector('.receipt-dialog')!.getBoundingClientRect()
  return {
    viewport: { width: innerWidth, height: innerHeight },
    mode: paper.dataset.mode,
    printRules,
    roll: rect(document.body.getBoundingClientRect()),
    paper: rect(outer),
    content,
    dialog: rect(dialog),
    paperScrollWidth: paper.scrollWidth,
    paperClientWidth: paper.clientWidth,
    documentScrollWidth: document.documentElement.scrollWidth,
    overflowing,
    text: paper.innerText,
    reprintFlags: paper.querySelectorAll('.receipt-kitchen-reprint').length,
    title: document.getElementById('receipt-dialog-title')?.textContent ?? '',
    boxes: textBoxes(paper),
  }
}

try {
  createApp({ render: () => h(ReceiptDialog, { sale, business, mode, onClose: () => {}, onPrinted: () => {} }) }).mount('#app')
  measure().then(report, fail)
} catch (error) {
  fail(error)
}
"""

INDEX_HTML = """<!doctype html>
<html lang="de-AT"><head><meta charset="utf-8"><title>Beleg-Layouttest</title>
<style>@media print { @page { size: 80mm 400mm !important; margin: 0; } }</style>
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
            f"--window-size={size[0]},{size[1]}", "--virtual-time-budget=20000", *extra]
    if NO_SANDBOX[0]:
        # Nur für die lokale Prüfseite auf 127.0.0.1, wenn die Umgebung keinen Sandbox-Namensraum erlaubt.
        args.append("--no-sandbox")
    return args


def run_chromium(binary, profile, size, extra):
    command = chromium_args(binary, profile, size, extra)
    output = subprocess.run(command, capture_output=True, text=True, timeout=120)
    if output.returncode != 0 and not NO_SANDBOX[0] and "sandbox" in output.stderr.lower():
        print("Hinweis: Chromium-Sandbox nicht verfügbar, Prüfseite läuft mit --no-sandbox.", flush=True)
        NO_SANDBOX[0] = True
        output = subprocess.run(chromium_args(binary, profile, size, extra), capture_output=True, text=True, timeout=120)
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
    # Für --screenshot entspricht die Fenstergröße bereits der Ansicht.
    output = run_chromium(binary, profile, size, [f"--screenshot={path}", url])
    if output.returncode != 0 or not Path(path).exists():
        raise RuntimeError(f"Bildschirmfoto fehlgeschlagen: {output.stderr[-1000:]}")


def inside(inner, outer, tolerance=1.0):
    return (inner["left"] >= outer["left"] - tolerance and inner["right"] <= outer["right"] + tolerance
            and inner["top"] >= outer["top"] - tolerance and inner["bottom"] <= outer["bottom"] + tolerance)


def overlap(a, b):
    return min(a["right"], b["right"]) - max(a["left"], b["left"]) > 0.5 and \
        min(a["bottom"], b["bottom"]) - max(a["top"], b["top"]) > 0.5


def check_receipt(name, data, size):
    check(data["viewport"] == {"width": size[0], "height": size[1]}, f"{name}: Ansicht {data['viewport']} statt {size}")
    check(data["documentScrollWidth"] <= size[0], f"{name}: Seite scrollt waagrecht ({data['documentScrollWidth']} px)")
    paper, content = data["paper"], data["content"]
    if name.startswith("print"):
        check(data["printRules"] > 5, f"{name}: Druckregeln nicht gefunden ({data['printRules']})")
        roll = data["roll"]
        check(abs(roll["width"] - ROLL_PX) <= 1, f"{name}: Testseite weicht von 80 mm Rollenbreite ab")
        check(abs(paper["width"] - PRINT_PX) <= 1,
              f"{name}: Druckbreite {paper['width']:.1f} px statt 72 mm ({PRINT_PX:.1f} px)")
        check(paper["left"] >= roll["left"] - 1 and paper["right"] <= roll["left"] + PRINT_PX + 1,
              f"{name}: Beleg ragt über die bedruckbaren 72 mm hinaus")
        for side in ("left", "right"):
            padding = abs(content[side] - paper[side])
            check(abs(padding - PADDING_PX) <= 1, f"{name}: Sicherheitsabstand {side} weicht von 4 mm ab")
    else:
        check(paper["right"] <= data["dialog"]["right"] and paper["left"] >= data["dialog"]["left"],
              f"{name}: Papier ragt aus dem Dialog")
    check(data["paperScrollWidth"] <= data["paperClientWidth"] + 1,
          f"{name}: Papier scrollt waagrecht ({data['paperScrollWidth']} > {data['paperClientWidth']})")
    for entry in data["overflowing"]:
        check(False, f"{name}: Element läuft über: {entry}")
    for box in data["boxes"]:
        for r in box["rects"]:
            check(r["left"] >= content["left"] - 0.5 and r["right"] <= content["right"] + 0.5,
                  f"{name}: Text „{box['text']}“ ragt mit x={r['left']:.1f}–{r['right']:.1f} über den Druckbereich "
                  f"{content['left']:.1f}–{content['right']:.1f}")
    flat = re.sub(r"\s+", "", data["text"])
    kitchen = data["mode"] in ("kitchen", "kitchen-copy")
    expected = [LONG_ITEM, LONG_EXTRA, LONG_NOTE, LONG_REGISTER] + ([] if kitchen else [LONG_NAME, LONG_ADDRESS])
    for value in expected:
        check(re.sub(r"\s+", "", value) in flat, f"{name}: „{value[:30]}…“ fehlt oder ist abgeschnitten")
    # Lange Wörter müssen wirklich umbrechen und dürfen nicht nur in einer Zeile stehen.
    long_boxes = [box for box in data["boxes"] if box["text"].startswith(LONG_ITEM[:20])]
    check(long_boxes and len(long_boxes[0]["rects"]) >= 2, f"{name}: langer Artikelname bricht nicht um")
    if data["mode"] == "kitchen-copy":
        check(data["reprintFlags"] == 2, f"{name}: Nachdruck nicht oben und unten gekennzeichnet")
        check("Nachdruck" in data["title"], f"{name}: Titel ohne Nachdruck")
    else:
        check(data["reprintFlags"] == 0, f"{name}: erster Bon fälschlich als Nachdruck markiert")


def print_pdf(binary, profile, url, path):
    """Druckt mit echtem Druckmedium in eine temporäre PDF-Datei (kein Drucker)."""
    output = run_chromium(binary, profile, (1024, 768),
                          ["--no-pdf-header-footer", f"--print-to-pdf={path}", url])
    if output.returncode != 0 or not Path(path).exists():
        raise RuntimeError(f"PDF-Ausgabe fehlgeschlagen: {output.stderr[-1000:]}")
    data = Path(path).read_bytes()
    check(data.startswith(b"%PDF-"), "PDF-Ausgabe ist keine PDF-Datei")
    pages = len(re.findall(rb"/Type\s*/Page[^s]", data))
    check(pages >= 1, "PDF-Ausgabe enthält keine Seite")
    return pages


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--screenshot-dir", type=Path)
    args = parser.parse_args()

    chromium = find_chromium()
    node = shutil.which("node") or sys.exit("FEHLER: node fehlt.")
    vite = ROOT / "node_modules/vite/bin/vite.js"
    if not vite.exists():
        sys.exit("FEHLER: Projektabhängigkeiten fehlen. Zuerst 'npm ci' ausführen.")

    texts = {"name": LONG_NAME, "address": LONG_ADDRESS, "register": LONG_REGISTER,
             "item": LONG_ITEM, "extra": LONG_EXTRA, "note": LONG_NOTE}
    with tempfile.TemporaryDirectory(prefix="receipt-layout-") as tmp_name:
        tmp = Path(tmp_name)
        (tmp / "index.html").write_text(INDEX_HTML)
        (tmp / "main.ts").write_text(MAIN_TS.replace("__TEXTS__", json.dumps(texts)))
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
                check_receipt(view, data, size)
                print(f"geprüft: {view} {size[0]}×{size[1]}, Papier {data['paper']['width']:.1f} px", flush=True)
                if args.screenshot_dir and view.startswith("preview"):
                    args.screenshot_dir.mkdir(parents=True, exist_ok=True)
                    path = args.screenshot_dir / f"receipt-layout-{view}.png"
                    screenshot(chromium, tmp / f"shot-{view}", url, size, path)
                    print(f"Bild: {path}", flush=True)
            for view in ("preview-original", "preview-kitchen-copy"):
                pdf = tmp / f"{view}.pdf"
                pages = print_pdf(chromium, tmp / f"pdf-{view}", f"{base}?view={view}", pdf)
                print(f"PDF-Druck ({view}): {pages} Seite(n), {pdf.stat().st_size} Byte, kein Drucker verwendet", flush=True)
                if args.screenshot_dir:
                    shutil.copy(pdf, args.screenshot_dir / f"receipt-layout-{view}.pdf")
        finally:
            server.shutdown()
            server.server_close()

    if FAILURES:
        print("FEHLGESCHLAGEN:", *FAILURES, sep="\n  ", file=sys.stderr)
        sys.exit(1)
    print("Beleg-Layouttest bestanden.")


if __name__ == "__main__":
    main()
