"""Check the documented matrix and generate an offline HTML gallery and JSON index."""
import argparse
import hashlib
import json
import re
import struct
from html import escape
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
SCREENS = {
    "R": "Kasse", "Z": "Zahlung", "H": "Verlauf", "K": "Sortiment",
    "S": "Schicht", "B": "Berichte", "E": "Einstellungen", "P": "Personal",
    "G": "Einrichtung und Geräte", "F": "RKSV", "W": "Wiederherstellung",
    "Q": "Belege", "I": "Eingabehilfen",
}


def inspect(path, width, height):
    data = path.read_bytes()
    if (not data.startswith(b"\x89PNG\r\n\x1a\n") or data[-8:-4] != b"IEND"
            or struct.unpack(">II", data[16:24]) != (width, height)):
        raise ValueError(f"Ungültiges Bild oder falsche Größe: {path}")
    return hashlib.sha256(data).hexdigest()


def generate(directory):
    spec = (ROOT / "docs/bedienelemente.md").read_text()
    targets = re.findall(r"^\| ([A-Z]\d\d) (★ )?([^|]+) \| ([^|]+) \| ([^|]+) \|$", spec, re.M)
    images, sections, hashes = [], [], {}
    main = 0
    for code, wide, state, steps, goal in targets:
        screen = SCREENS[code[0]]
        engine = "Tauri · WebKitGTK" if code == "W06" else "Chromium"
        figures = []
        for width in ([940, 1024, 1366] if wide else [940, 1024]):
            height = 640 if width == 940 else 768
            stem = f"{code}-{width}x{height}"
            primary = directory / (stem + ".png")
            main += 1
            links = []
            extra = sorted(directory.glob(stem + "-*.png"))
            for path in [primary, *extra]:
                digest = inspect(path, width, height)
                scroll = path.stem[len(stem):].lstrip("-")
                if not scroll:
                    if digest in hashes:
                        raise ValueError(f"Identische Hauptbilder: {path.name}, {hashes[digest]}")
                    hashes[digest] = path.name
                else:
                    match = re.fullmatch(r"(oben|unten)([0-9]*)", scroll)
                    if not match:
                        raise ValueError(f"Unbekannter Bildname: {path.name}")
                    direction, page = match.groups()
                    text = f"↑ {page}" if direction == "oben" else f"↓ {page}"
                    links.append(f'<a href="{path.name}">{text if page else direction}</a>')
                images.append(dict(id=code, screen=screen, state=state, width=width, height=height,
                                   theme="light", engine=engine, scroll=scroll, file=path.name, sha256=digest))
            label = f"{width} × {height}"
            figures.append(f'<figure><a href="{primary.name}"><img loading="lazy" src="{primary.name}" '
                           f'width="{width}" height="{height}" alt="{code} {label}">{label}</a> '
                           f'{" · ".join(links)}</figure>')
        steps = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", steps)
        goal = re.sub(r"\[([^\]]+)\]\([^)]+\)", r"\1", goal)
        sections.append(f'<section id="{code}"><h2><a href="#{code}">{code}</a> · {screen} · {escape(state)}</h2>'
                        f'<small>{engine} · Hell</small><p>{escape(steps)}</p><details><summary>Prüfziel</summary>'
                        f'{escape(goal)}</details><div>{"".join(figures)}</div></section>')
    if len(targets) != 124 or main != 261 or len(set(i["id"] for i in images)) != len(targets):
        raise ValueError("Zielmatrix prüfen")
    if len(images) != len(list(directory.glob("*.png"))):
        raise ValueError("Unerwartete PNG-Dateien im Aufnahmeordner")
    summary = f"{len(targets)} Zustände · {main} Hauptbilder · {len(images)-main} Scrollbilder"
    navigation = " ".join(f'<a href="#{key}01">{value}</a>' for key, value in SCREENS.items())
    gallery = f"""<!doctype html>
<html lang="de-AT"><meta charset="utf-8"><meta name="viewport" content="width=device-width">
<title>Imbuss · Bedienelemente</title>
<style>
body{{font:16px/1.5 system-ui;color:#122840;background:#f3f6fa;margin:0 auto;max-width:1600px}}
header,section,nav{{padding:14px 2vw}}nav{{display:flex;flex-wrap:wrap;gap:6px 16px;background:#122840}}
nav a{{color:white}}a{{color:#175cd3}}h1,h2,p{{margin:6px 0}}small{{color:#53687f}}
section{{background:white;border-bottom:1px solid #cfdbea}}
div{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,380px),1fr));gap:16px}}
figure{{margin:14px 0}}img{{display:block;width:100%;height:auto;margin-bottom:8px}}
</style>
<header><h1>Imbuss · Bedienelemente</h1>{summary} · <a href="index.json">JSON</a>
<p>Helles Systemdesign · de-AT · Europe/Vienna · Originalgröße per Bildklick</p>
<p>↑ und ↓ zeigen Zwischenschritte ab dem Hauptbild. „oben“ und „unten“ führen zum jeweiligen Ende.</p>
<p>Lokale Testdaten. Chromium mit simulierten Desktop-Antworten am 22.12.2026 um 12 Uhr.
W06 zeigt den Neustart der Linux-App mit eigener Demodatenbank und Systemzeit.</p></header>
<nav>{navigation}</nav>{"".join(sections)}</html>"""
    (directory / "index.json").write_text(json.dumps(images, ensure_ascii=False, indent=2) + "\n")
    (directory / "index.html").write_text(gallery)
    print(summary, directory / "index.html")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    generate(parser.parse_args().directory)
