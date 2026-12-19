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
timeout 90s xvfb-run -a -s "-screen 0 940x640x24 -nolisten tcp" dbus-run-session -- \
  cargo test --manifest-path src-tauri/Cargo.toml --locked --features tauri/custom-protocol fiscal_desktop -- --ignored --nocapture
test -f "$work/passed"
python3 - "$work" <<'PY'
import json, pathlib, sqlite3, sys
work = pathlib.Path(sys.argv[1])
db = next((work/'data').glob('*/demo.sqlite3'))
with sqlite3.connect(db) as conn:
    rows = conn.execute('SELECT kind, receipt FROM fiscal_receipts ORDER BY number').fetchall()
    assert [r[0] for r in rows] == ['start', 'training', 'zero', 'closing']
    (work/'codes.json').write_text(json.dumps([json.loads(r[1])['qrCode'] for r in rows]))
    (work/'test-key').write_text(json.loads(conn.execute('SELECT config FROM fiscal_state').fetchone()[0])['aes'])
PY
node tests/rksv/rksv-pruefung.mjs --dep "$work"/data/*/Exporte/DEP-*.json --qr "$work/codes.json" --aes-schluessel "$work/test-key"
