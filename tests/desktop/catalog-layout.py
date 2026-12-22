#!/usr/bin/env python3
"""Gerenderter Layouttest für Kassenraster und Extras-Auswahl.

Baut eine temporäre Prüfseite mit Vite, liefert sie lokal aus, rendert die
echten Vue-Komponenten (RegisterScreen mit ProductGrid sowie LineEditor) in
Headless-Chromium und prüft die gemessenen Rechtecke:

* 940 × 640 mit 153 Zeichen langer Warengruppe: Raster und Gruppen bleiben in
  der verfügbaren Breite, alle drei Produktspalten sind erreichbar, die
  Überschrift wird gekürzt.
* 940 × 640 Extras-Dialog mit „Knoblauchmayonnaise“ (+ 1,00 €): Name und Preis
  bleiben in der eigenen Taste, keine Taste überlappt eine andere, ein Tipp auf
  den Preis trifft die eigene Taste.
* 1024 × 768 Standardsortiment: das ursprüngliche Raster mit drei Spalten
  passt ohne Scrollen.
* Bei geteilter Zahlung bleiben die Zifferntasten beim Eingeben am selben Ort.
  Zwei Tipps auf dieselbe Stelle ergeben 22 € Karte und 9,50 € bar.
* 940 × 640 Aktionseditor: die Tasten folgen dem Katalog, Eingabe und
  native Auswahl haben dieselbe Höhe und Rundung. Ungültige Preise sind markiert.
* 940 × 640 und 1024 × 768: Warengruppenaktionen und Aufpreise bis zum
  Höchstpreis passen in die verfügbaren Spalten.
* 940 × 640 und 1024 × 768 Sortimentsverwaltung mit Käsekrainer zum
  Höchstpreis 1.000.000,00 € und Kaffee-Symbol bei geöffneter Symbolgalerie:
  In Editor- und Galerievorschau stehen Name, Preis und Illustration in
  getrennten Flächen, der Preis wird nicht gekürzt, Galerie und ihre
  Schaltflächen bleiben in der Ansicht. Nach „Übernehmen“ trifft ein Tipp auf
  den USt-Satz 20 % zunächst die Tippsperre und erst nach 450 ms den Knopf.

Aufruf im Projektverzeichnis (kein Netz nötig, nur 127.0.0.1):

    python3 tests/desktop/catalog-layout.py [--screenshot-dir /tmp/ordner]

Benötigt Node mit installierten Projektabhängigkeiten und Chromium
(Umgebungsvariable CHROMIUM oder chromium/chromium-browser/google-chrome im PATH).
Mit --screenshot-dir werden zusätzlich PNG-Bilder der Ansichten abgelegt.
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
LONG_LABEL = ("Grillspezialitäten und warme Speisen vom Holzkohlengrill "
              "mit hausgemachten Saucen, frischem Gebäck und regionalen Beilagen "
              "aus dem Weinviertel und der Steiermark")[:153]
assert len(LONG_LABEL) == 153

VIEWS = {
    "register-lang": (940, 640),
    "extras": (940, 640),
    "register-standard": (1024, 768),
    "split-940": (940, 640),
    "split-1024": (1024, 768),
    "offers": (940, 640),
    "compact-940": (940, 640),
    "compact-1024": (1024, 768),
    "symbol-940": (940, 640),
    "symbol-1024": (1024, 768),
}

MAIN_TS = r"""
import { createApp, h } from 'vue'
import RegisterScreen from '@root/app/components/RegisterScreen.vue'
import LineEditor from '@root/app/components/register/LineEditor.vue'
import CatalogManager from '@root/app/components/catalog/CatalogManager.vue'
import { createDefaultCatalog } from '@root/app/domain/catalog'

const view = new URLSearchParams(location.search).get('view') ?? 'register-standard'
const LONG_LABEL = __LONG_LABEL__
const out = document.getElementById('result')!
const report = (data: unknown) => { out.textContent = JSON.stringify(data) }
const fail = (error: unknown) => report({ error: String(error) })
// Ohne requestAnimationFrame: Headless-Chromium mit virtueller Zeit liefert Frames nicht zuverlässig.
// getBoundingClientRect erzwingt ohnehin ein frisches Layout.
const frame = () => new Promise(resolve => setTimeout(resolve, 100))
const fontsReady = () => Promise.race([document.fonts.ready, new Promise(resolve => setTimeout(resolve, 3000))])
const rect = (el: Element) => { const r = el.getBoundingClientRect(); return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height } }

async function until(check: () => boolean) {
  for (let i = 0; i < 200; i++) {
    if (check()) return
    await new Promise(resolve => setTimeout(resolve, 25))
  }
  throw new Error('Ansicht wurde nicht rechtzeitig gerendert')
}

const noop = async () => { throw new Error('Layouttest') }
function storage(catalog: ReturnType<typeof createDefaultCatalog>) {
  return {
    getCatalog: async () => catalog,
    saveCatalog: async (value: typeof catalog) => value,
    reserve: noop, confirmCard: noop, release: noop, park: noop,
    listParked: async () => [], discard: noop,
    listSales: async () => ({ sales: [], hasMore: false }), reverse: noop, confirmRefund: noop,
  }
}

async function measureGrid() {
  await until(() => document.querySelectorAll('.product-button').length > 0)
  await fontsReady()
  await frame()
  const grid = document.querySelector('.product-grid')!
  const groups = [...document.querySelectorAll('.category-group')].map(group => {
    const label = group.querySelector('.category-label') as HTMLElement
    return {
      label: label.textContent,
      group: rect(group),
      heading: rect(group.querySelector('h2')!),
      labelBox: rect(label),
      labelTruncated: label.scrollWidth > label.clientWidth + 1,
      buttons: [...group.querySelectorAll('.product-button')].map(button => ({
        box: rect(button),
        name: rect(button.querySelector('.product-name')!),
        price: rect(button.querySelector('.product-price')!),
      })),
    }
  })
  return {
    viewport: { width: innerWidth, height: innerHeight },
    documentScrollWidth: document.documentElement.scrollWidth,
    grid: rect(grid),
    gridClientWidth: grid.clientWidth,
    gridScrollWidth: grid.scrollWidth,
    gridClientHeight: grid.clientHeight,
    gridScrollHeight: grid.scrollHeight,
    groups,
  }
}

async function measureSplit() {
  const button = (selector: string) => document.querySelector<HTMLButtonElement>(selector)!
  await until(() => !!button('.product-button:not(:disabled)'))
  button('.product-button').click()
  await frame()
  button('.checkout-button').click()
  await until(() => !!button('[data-mode=split]'))
  button('[data-mode=split]').click()
  await until(() => !!document.querySelector('.cash-pad [role=alert]'))
  const card = document.querySelector<HTMLInputElement>('#payment-card-amount')!
  card.focus()
  await fontsReady()
  await frame()
  const two = [...document.querySelectorAll('.cash-pad button')].find(key => key.textContent === '2')!
  const first = rect(two)
  // Beide Tipps treffen dieselbe Bildschirmkoordinate, auch wenn sich die Taste verschiebt.
  const x = first.left + first.width / 2
  const y = first.top + first.height / 2
  const positions = [first]
  for (let i = 0; i < 2; i++) {
    const hit = document.elementFromPoint(x, y) as HTMLElement
    hit.click()
    await frame()
    positions.push(rect(two))
  }
  button('.quick-button').click()
  await frame()
  positions.push(rect(two))
  return {
    viewport: { width: innerWidth, height: innerHeight },
    positions,
    card: card.value,
    cash: document.querySelector<HTMLInputElement>('#payment-cash-given')!.value,
    ready: !button('.confirm-button').disabled,
  }
}

async function measureExtras() {
  await until(() => document.querySelectorAll('.extra-option').length > 0)
  await fontsReady()
  await frame()
  const options = [...document.querySelectorAll('.extra-option')]
  return {
    viewport: { width: innerWidth, height: innerHeight },
    options: options.map((option, index) => {
      const price = option.querySelector('.extra-price')!
      const name = option.querySelector('.extra-name')!
      const p = price.getBoundingClientRect()
      const n = name.getBoundingClientRect()
      const priceHit = document.elementFromPoint(p.left + p.width / 2, p.top + p.height / 2)
      const nameHit = document.elementFromPoint(n.right - 2, n.top + n.height / 2)
      return {
        text: name.textContent,
        box: rect(option),
        name: rect(name),
        price: rect(price),
        nameScrollWidth: (name as HTMLElement).scrollWidth,
        nameClientWidth: (name as HTMLElement).clientWidth,
        priceHitsOwn: !!priceHit && option.contains(priceHit),
        nameHitsOwn: !!nameHit && option.contains(nameHit),
        index,
      }
    }),
  }
}

function previewParts(tile: Element, prefix: string) {
  const price = tile.querySelector(`.${prefix}-price`) as HTMLElement
  const name = tile.querySelector(`.${prefix}-name`) as HTMLElement
  return {
    tile: rect(tile),
    name: rect(name),
    price: rect(price),
    art: rect(tile.querySelector(`.${prefix}-art`)!),
    priceText: price.textContent!.replace(/\u00a0/g, ' '),
    priceClipped: price.scrollWidth > price.clientWidth + 1,
    nameText: name.textContent,
  }
}

async function measureCompact() {
  await until(() => !!document.querySelector('.money.small input'))
  await fontsReady()
  await frame()
  const categories = document.querySelector('.categories')!
  const actions = categories.querySelector('.button-row')!
  const add = categories.querySelector('.add-category')!
  const extras = document.querySelector('.extra-list')!
  extras.scrollIntoView({ block: 'center' })
  return {
    viewport: { width: innerWidth, height: innerHeight },
    iconWidth: rect(add.querySelector('svg')!).width,
    categoryOverflow: categories.scrollWidth - categories.clientWidth,
    actionWidths: [...actions.querySelectorAll('button')].map(button => rect(button).width),
    actionSpace: actions.clientWidth - actions.scrollWidth,
    prices: [...extras.querySelectorAll<HTMLInputElement>('.money.small input')].map(input => ({
      value: input.value,
      clipped: input.scrollWidth > input.clientWidth,
      prefixGap: rect(input).left + parseFloat(getComputedStyle(input).paddingLeft) - rect(input.previousElementSibling!).right,
      inside: rect(input).right <= rect(extras).right,
    })),
  }
}

async function measureOffers() {
  const open = document.querySelector<HTMLButtonElement>('.head-actions button')!
  open.click()
  await until(() => !!document.querySelector('.offers nav button'))
  document.querySelector<HTMLButtonElement>('.offers nav button')!.click()
  await until(() => !!document.querySelector('.offers select'))
  await fontsReady()
  const control = (el: Element) => {
    const style = getComputedStyle(el)
    return { height: rect(el).height, radius: style.borderRadius, weight: style.fontWeight, font: style.fontFamily }
  }
  const apply = document.querySelector<HTMLButtonElement>('.offers header button:last-child')!
  const enter = async (input: HTMLInputElement, value: string) => {
    input.value = value
    input.dispatchEvent(new Event('input', { bubbles: true }))
    await frame()
  }
  const price = document.querySelector<HTMLInputElement>('.offers input[inputmode="decimal"]')!
  await enter(document.querySelector<HTMLInputElement>('.offers input')!, 'Menü')
  await enter(price, '10,00')
  const add = document.querySelector<HTMLButtonElement>('.offers .fields button')!
  add.click()
  add.click()
  await frame()
  const component = document.querySelectorAll<HTMLInputElement>('.offers input[inputmode="decimal"]')[1]!
  const errors = []
  for (const [field, valid] of [[price, '10,00'], [component, '5,00']] as const) {
    const normal = getComputedStyle(field).borderColor
    await enter(field, 'x')
    const marked = field.getAttribute('aria-invalid') === 'true' && getComputedStyle(field).borderColor !== normal
    const blocked = apply.disabled && !!document.querySelector('.offers [role=alert]')
    await enter(field, valid)
    errors.push({ marked, blocked, restored: field.getAttribute('aria-invalid') === 'false' && !apply.disabled })
  }
  return {
    viewport: { width: innerWidth, height: innerHeight },
    errors,
    open: control(open),
    apply: control(apply),
    field: control(document.querySelector('.offers input')!),
    select: control(document.querySelector('.offers select')!),
  }
}

async function measureSymbols() {
  await until(() => !!document.querySelector('.preview-tile'))
  await fontsReady()
  await frame()
  const editor = previewParts(document.querySelector('.preview-tile')!, 'preview')
  ;(document.querySelector('.symbol-button') as HTMLButtonElement).click()
  await until(() => !!document.querySelector('.gallery-preview'))
  await new Promise(resolve => setTimeout(resolve, 500))
  await frame()
  const gallery = document.querySelector('.gallery')!
  const checked = document.querySelector('.symbol-option[aria-checked="true"]') as HTMLElement
  const result = {
    viewport: { width: innerWidth, height: innerHeight },
    editor,
    gallery: rect(gallery),
    galleryPreview: previewParts(document.querySelector('.gallery-preview')!, 'gp'),
    actions: [...document.querySelectorAll('.gallery-actions button')].map(button => rect(button)),
    checked: checked?.dataset.art,
    options: document.querySelectorAll('.symbol-option').length,
    shieldAfterClose: '',
    vatAfterGuard: '',
  }
  if (new URLSearchParams(location.search).has('shot')) return result
  // Doppeltipp-Schutz: Position des USt-Knopfs 20 % unter der geschlossenen Galerie.
  ;(document.querySelector('.gallery-done') as HTMLButtonElement).click()
  await frame()
  const vat = [...document.querySelectorAll('[aria-labelledby="cm-vat"] button')].at(-1)!
  vat.scrollIntoView({ block: 'center' })
  const v = vat.getBoundingClientRect()
  const x = v.left + v.width / 2
  const y = v.top + v.height / 2
  result.shieldAfterClose = document.elementFromPoint(x, y)?.className ?? ''
  await new Promise(resolve => setTimeout(resolve, 500))
  const hit = document.elementFromPoint(x, y)
  result.vatAfterGuard = hit && vat.contains(hit) ? vat.textContent!.trim() : String(hit?.className)
  return result
}

try {
  if (view.startsWith('split-')) {
    const catalog = createDefaultCatalog()
    catalog.products[0]!.unitPriceCents = 3150
    createApp({ render: () => h(RegisterScreen, { storage: storage(catalog), saveSale: noop }) }).mount('#app')
    measureSplit().then(report, fail)
  } else if (view === 'offers') {
    createApp({ render: () => h(CatalogManager, { catalog: createDefaultCatalog() }) }).mount('#app')
    measureOffers().then(report, fail)
  } else if (view.startsWith('compact-')) {
    const catalog = createDefaultCatalog()
    catalog.products[0]!.extras = [
      { id: 'sauce', name: 'Sauce', priceCents: 10_000 },
      { id: 'kaese', name: 'Extra Käse', priceCents: 100_000_000 },
    ]
    createApp({ render: () => h(CatalogManager, { catalog }) }).mount('#app')
    measureCompact().then(report, fail)
  } else if (view.startsWith('symbol-')) {
    const catalog = createDefaultCatalog()
    catalog.products[0] = { ...catalog.products[0]!, unitPriceCents: 100_000_000, buttonArt: 'kaffee' }
    createApp({ render: () => h(CatalogManager, { catalog, onSave: () => {}, onCancel: () => {} }) }).mount('#app')
    measureSymbols().then(report, fail)
  } else if (view === 'extras') {
    const extras = [
      { id: 'knoblauchmayo', name: 'Knoblauchmayonnaise', priceCents: 100 },
      { id: 'scharf', name: 'Scharf', priceCents: 0 },
      { id: 'extra-kase', name: 'Extra Käse', priceCents: 100 },
      { id: 'roestzwiebeln', name: 'Röstzwiebeln', priceCents: 50 },
    ]
    const line = { lineId: 'k-1', productId: 'kaesekrainer', name: 'Käsekrainer', unitPriceCents: 450, quantity: 1, extras: [], note: '', vatRate: 10 }
    createApp({ render: () => h(LineEditor, { line, availableExtras: extras, onSave: () => {}, onCancel: () => {} }) }).mount('#app')
    measureExtras().then(report, fail)
  } else {
    const catalog = createDefaultCatalog()
    if (view === 'register-lang') catalog.categories[0] = { ...catalog.categories[0]!, label: LONG_LABEL }
    createApp({ render: () => h(RegisterScreen, { storage: storage(catalog), saveSale: noop }) }).mount('#app')
    until(() => view !== 'register-lang' || document.querySelector('.category-label')?.textContent === LONG_LABEL)
      .then(measureGrid).then(report, fail)
  }
} catch (error) {
  fail(error)
}
"""

INDEX_HTML = """<!doctype html>
<html lang="de-AT"><head><meta charset="utf-8"><title>Layouttest</title>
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
    # In der Sortimentsverwaltung beansprucht die senkrechte Bildlaufleiste Platz.
    scrollbar_flags = [] if "view=compact-" in extra[-1] else ["--hide-scrollbars"]
    args = [binary, "--headless=new", "--disable-gpu", "--no-first-run", *scrollbar_flags,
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


def check_grid(name, data, size, require_fit):
    check(data["viewport"] == {"width": size[0], "height": size[1]},
          f"{name}: Ansicht {data['viewport']} statt {size}")
    check(data["documentScrollWidth"] <= size[0], f"{name}: Seite scrollt waagrecht ({data['documentScrollWidth']} px)")
    grid = data["grid"]
    check(grid["right"] <= size[0] + 0.5, f"{name}: Raster endet bei {grid['right']:.1f} px außerhalb der Ansicht")
    check(data["gridScrollWidth"] <= data["gridClientWidth"] + 1,
          f"{name}: Raster ist breiter als sichtbar ({data['gridScrollWidth']} > {data['gridClientWidth']})")
    check(len(data["groups"]) == 3, f"{name}: {len(data['groups'])} statt 3 Warengruppen")
    for group in data["groups"]:
        label = (group["label"] or "")[:30]
        check(group["group"]["right"] <= grid["right"] + 1, f"{name}: Gruppe „{label}…“ ragt über das Raster")
        check(group["heading"]["right"] <= grid["right"] + 1, f"{name}: Überschrift „{label}…“ ragt über das Raster")
        lefts = sorted({round(button["box"]["left"]) for button in group["buttons"]})
        if len(group["buttons"]) >= 3:
            check(len(lefts) == 3, f"{name}: Gruppe „{label}…“ hat {len(lefts)} statt 3 Spalten")
        for button in group["buttons"]:
            box = button["box"]
            check(box["left"] >= grid["left"] - 1 and box["right"] <= grid["right"] + 1,
                  f"{name}: Taste bei x={box['left']:.0f}–{box['right']:.0f} außerhalb des Rasters")
            check(box["width"] >= 120, f"{name}: Taste nur {box['width']:.0f} px breit")
            check(inside(button["name"], box) and inside(button["price"], box),
                  f"{name}: Text ragt aus einer Taste")
        for i, a in enumerate(group["buttons"]):
            for b in group["buttons"][i + 1:]:
                check(not overlap(a["box"], b["box"]), f"{name}: Tasten überlappen in „{label}…“")
    if require_fit:
        check(data["gridScrollHeight"] <= data["gridClientHeight"] + 1,
              f"{name}: Standardraster passt nicht ohne Scrollen ({data['gridScrollHeight']} > {data['gridClientHeight']})")


def check_long_heading(data):
    first = data["groups"][0]
    check(first["label"] == LONG_LABEL, "register-lang: lange Warengruppe wird nicht angezeigt")
    check(first["labelTruncated"], "register-lang: lange Überschrift wird nicht gekürzt")


def check_extras(data, size):
    check(data["viewport"] == {"width": size[0], "height": size[1]}, f"extras: Ansicht {data['viewport']} statt {size}")
    options = data["options"]
    check(len(options) == 4, f"extras: {len(options)} statt 4 Extras")
    for option in options:
        text = option["text"]
        check(inside(option["name"], option["box"]), f"extras: Name „{text}“ ragt aus seiner Taste")
        check(inside(option["price"], option["box"]), f"extras: Preis von „{text}“ ragt aus seiner Taste")
        check(not overlap(option["name"], option["price"]), f"extras: Name und Preis von „{text}“ überlappen")
        check(option["nameScrollWidth"] <= option["nameClientWidth"] + 1, f"extras: Name „{text}“ läuft über")
        check(option["priceHitsOwn"], f"extras: Tipp auf den Preis von „{text}“ trifft eine andere Taste")
        check(option["nameHitsOwn"], f"extras: Tipp auf das Namensende von „{text}“ trifft eine andere Taste")
    for i, a in enumerate(options):
        for b in options[i + 1:]:
            check(not overlap(a["box"], b["box"]), f"extras: „{a['text']}“ und „{b['text']}“ überlappen")


def check_preview(name, part, label):
    check(part["priceText"] == "€ 1.000.000,00", f"{name}: {label} zeigt {part['priceText']!r}")
    check(not part["priceClipped"], f"{name}: Preis in der {label} ist gekürzt")
    for key in ("name", "price", "art"):
        check(inside(part[key], part["tile"]), f"{name}: {key} ragt aus der {label}")
    check(not overlap(part["price"], part["art"]), f"{name}: Illustration verdeckt den Preis in der {label}")
    check(not overlap(part["name"], part["art"]), f"{name}: Illustration verdeckt den Namen in der {label}")
    check(part["art"]["width"] >= 40, f"{name}: Illustration in der {label} nur {part['art']['width']:.0f} px breit")


def check_symbols(name, data, size):
    check(data["viewport"] == {"width": size[0], "height": size[1]}, f"{name}: Ansicht {data['viewport']} statt {size}")
    check_preview(name, data["editor"], "Editorvorschau")
    check_preview(name, data["galleryPreview"], "Galerievorschau")
    viewport = {"left": 0, "top": 0, "right": size[0], "bottom": size[1]}
    check(inside(data["gallery"], viewport), f"{name}: Galerie ragt aus der Ansicht")
    for action in data["actions"]:
        check(inside(action, data["gallery"]), f"{name}: Galerieschaltfläche außerhalb der Galerie")
        check(action["height"] >= 44, f"{name}: Galerieschaltfläche nur {action['height']:.0f} px hoch")
    check(data["options"] == 17, f"{name}: {data['options']} statt 17 Symbole")
    check(data["checked"] == "kaffee", f"{name}: markiert ist {data['checked']!r} statt Kaffee")
    check("tap-shield" in data["shieldAfterClose"],
          f"{name}: Tipp nach Übernehmen trifft {data['shieldAfterClose']!r} statt der Tippsperre")
    check(data["vatAfterGuard"] == "20 %", f"{name}: nach der Sperre trifft der Tipp {data['vatAfterGuard']!r}")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--screenshot-dir", type=Path)
    args = parser.parse_args()

    chromium = find_chromium()
    node = shutil.which("node") or sys.exit("FEHLER: node fehlt.")
    vite = ROOT / "node_modules/vite/bin/vite.js"
    if not vite.exists():
        sys.exit("FEHLER: Projektabhängigkeiten fehlen. Zuerst 'npm ci' ausführen.")

    with tempfile.TemporaryDirectory(prefix="catalog-layout-") as tmp_name:
        tmp = Path(tmp_name)
        (tmp / "index.html").write_text(INDEX_HTML)
        (tmp / "main.ts").write_text(MAIN_TS.replace("__LONG_LABEL__", json.dumps(LONG_LABEL)))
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
                if view == "extras":
                    check_extras(data, size)
                elif view.startswith("split-"):
                    positions = data["positions"]
                    check(all(box == positions[0] for box in positions),
                          f"{view}: Zifferntaste 2 verschiebt sich: {positions}")
                    check(data["card"] == "22" and data["cash"] == "9,50" and data["ready"],
                          f"{view}: falsche Aufteilung nach zwei Tipps und Passend: {data['card']} / {data['cash']}")
                elif view.startswith("compact-"):
                    check(data["viewport"] == {"width": size[0], "height": size[1]}, f"{view}: falsche Ansicht")
                    check(data["iconWidth"] >= 18, f"{view}: Symbol zu klein ({data['iconWidth']} px)")
                    check(data["categoryOverflow"] <= 0 and data["actionSpace"] >= 0,
                          f"{view}: Warengruppen scrollen waagrecht")
                    check(len(data["actionWidths"]) == 3 and min(data["actionWidths"]) >= 44,
                          f"{view}: Warengruppenaktionen zu klein")
                    check([p["value"] for p in data["prices"]] == ["100,00", "1000000,00"], f"{view}: falsche Preise")
                    for price in data["prices"]:
                        check(not price["clipped"] and price["prefixGap"] >= 2 and price["inside"],
                              f"{view}: Aufpreis nicht vollständig lesbar: {price}")
                elif view == "offers":
                    for label, result in zip(("Aktionspreis", "Komponentenpreis"), data["errors"]):
                        check(all(result.values()), f"{label}: Fehleranzeige oder Korrektur fehlerhaft: {result}")
                    check(data["apply"] == data["open"], f"Übernehmen weicht von Aktionen ab: {data}")
                    check(data["field"] == data["select"], f"Auswahl weicht vom Eingabefeld ab: {data}")
                    for key in ("open", "field"):
                        style = data[key]
                        check(style["height"] == 48 and style["radius"] == "12px" and "DM Sans" in style["font"],
                              f"Unerwartete Katalogmaße oder Schrift für {key}: {style}")
                elif view.startswith("symbol-"):
                    check_symbols(view, data, size)
                else:
                    check_grid(view, data, size, require_fit=view == "register-standard")
                    if view == "register-lang":
                        check_long_heading(data)
                print(f"geprüft: {view} {size[0]}×{size[1]}", flush=True)
                if args.screenshot_dir:
                    args.screenshot_dir.mkdir(parents=True, exist_ok=True)
                    path = args.screenshot_dir / f"catalog-layout-{view}.png"
                    # Symbolansichten mit geöffneter Galerie fotografieren.
                    shot_url = f"{url}&shot=1" if view.startswith("symbol-") else url
                    screenshot(chromium, tmp / f"shot-{view}", shot_url, size, path)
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
