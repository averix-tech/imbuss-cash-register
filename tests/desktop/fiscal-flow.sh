#!/usr/bin/env bash
# Nur das Rust-Testprogramm enthält den Simulator. Die WebView nutzt den Nuxt-Build.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d /tmp/imbuss-fiscal-test-XXXXXXXX)
trap 'rm -rf "$work"' EXIT
export XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config" XDG_CACHE_HOME="$work/cache"
export GDK_BACKEND=x11 GDK_SCALE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1
export RKSV_DESKTOP_TMP="$work"
cargo test --manifest-path src-tauri/Cargo.toml --locked --features tauri/custom-protocol --no-run
run_desktop() {
  timeout 180s xvfb-run -a -s "-screen 0 940x640x24 -nolisten tcp" dbus-run-session -- \
    cargo test --manifest-path src-tauri/Cargo.toml --locked --features tauri/custom-protocol fiscal_desktop -- --ignored --nocapture 2>&1 | tee -a "$work/desktop.log"
  test -f "$work/passed"
}
run_desktop
python3 - "$work" <<'PY'
import csv, json, pathlib, sqlite3, sys
work = pathlib.Path(sys.argv[1])
corrupt = bytearray((work/'schicht.imbuss').read_bytes())
corrupt[-1] ^= 1
(work/'schicht.imbuss.defekt').write_bytes(corrupt)
db = next((work/'data').glob('*/demo.sqlite3'))
with sqlite3.connect(db) as conn:
    rows = conn.execute('SELECT kind, receipt FROM fiscal_receipts ORDER BY number').fetchall()
    kinds = [r[0] for r in rows]
    assert kinds == ['start', 'sale', 'sale', 'collective', 'sale', 'training', 'zero', 'closing'], kinds
    # Nur der Verkauf während des erfassten Ausfalls ist unsigniert.
    assert [json.loads(r[1])['signed'] for r in rows[1:5]] == [True, False, True, True]
    # Vollständige Schicht: Eröffnung mit 100 €, drei Barverkäufe, Abschluss ohne Differenz.
    assert conn.execute('SELECT opening_cents, expected_cents, counted_cents, difference_cents, closed_at IS NOT NULL '
                        'FROM shifts').fetchall() == [(10000, 12720, 12720, 0, 1)]
    assert conn.execute('SELECT kind, amount_cents FROM journal_entries ORDER BY id').fetchall() == [
        ('shift_open', 10000), ('deposit', 2000), ('withdrawal', -750),
        ('sale', 490), ('sale', 490), ('sale', 490), ('shift_close', 12720)]
    with next((db.parent/'Exporte').glob('tagesbericht-*.csv')).open(encoding='utf-8-sig') as file:
        report = list(csv.reader(file, delimiter=';'))
    assert ['Umsatz', '', '14,70'] in report
    assert ['Einlagen', '20,00'] in report and ['Entnahmen', '-7,50'] in report
    assert ['Bargeldänderung', '27,20'] in report
    assert [row[3] for row in report if row and row[0].startswith('J-')] == ['SCH-1', 'B-1', 'B-2', 'V-1', 'V-2', 'V-3']
    print('Kopie ohne weitere Buchung, CSV mit 14,70 € Umsatz und 27,20 € Bargeldänderung geprüft.')
    assert conn.execute('SELECT COUNT(*) FROM sales').fetchone() == (3,)
    (work/'letzter-beleg').write_text(json.loads(rows[-1][1])['qrCode'])
    (work/'codes.json').write_text(json.dumps([json.loads(r[1])['qrCode'] for r in rows]))
    (work/'test-key').write_text(json.loads(conn.execute('SELECT config FROM fiscal_state').fetchone()[0])['aes'])
PY
node tests/rksv/rksv-pruefung.mjs --dep "$work"/data/*/Exporte/DEP-*.json --qr "$work/codes.json" --aes-schluessel "$work/test-key"

# Ersatzgerät mit denselben Testbelegen, aber ohne vorhandene Installation.
mv "$work/data" "$work/original"
rm "$work/passed"
run_desktop
python3 - "$work" <<'END'
import pathlib, re, sqlite3, sys
work = pathlib.Path(sys.argv[1])
original = next((work/'original').glob('*/demo.sqlite3'))
restored = next((work/'data').glob('*/Bestand/demo.sqlite3'))
with sqlite3.connect(original) as a, sqlite3.connect(restored) as b:
    for table in ('fiscal_receipts', 'fiscal_state', 'fiscal_events', 'sales', 'shifts', 'journal_entries', 'payments', 'cash_movements'):
        sql = f'SELECT * FROM {table} ORDER BY rowid'
        assert a.execute(sql).fetchall() == b.execute(sql).fetchall(), table
    for conn in (a, b):
        # Auch den Inhalt der entschlüsselten, wiederhergestellten Sicherung prüfen.
        assert not conn.execute("""SELECT 1 FROM fiscal_events, json_tree(fiscal_events.event)
            WHERE lower(json_tree.key) IN ('pin', 'cardpin', 'card_pin')""").fetchone()
        assert not conn.execute("SELECT 1 FROM fiscal_state WHERE lower(config) LIKE '%cardpin%'").fetchone()
# Nur eigenständige Testwerte suchen, keine Teilfolgen zufälliger Zeitstempel.
markers = re.compile(rb'(?<![0-9])(?:805917|781036)(?![0-9])')
for path in [work/'desktop.log', work/'schicht.imbuss', *original.parent.rglob('*'), *restored.parent.rglob('*')]:
    if path.is_file() and (path.suffix in {'.log', '.imbuss', '.csv', '.json'} or '.sqlite3' in path.name):
        assert not markers.search(path.read_bytes()), 'PIN in ' + path.name
print('PIN-Prüfung bestanden für Protokoll, SQLite, Fiskaljournal, Sicherung, Wiederherstellung, CSV und DEP.')
print('Ersatzkasse geprüft: falscher Nachweis abgelehnt, 8 Fiskalbelege und Schicht unverändert.')
END
