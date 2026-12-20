#!/usr/bin/env bash
# Simulierter Verkaufstag an der gebauten Tauri-Release-App (Imbuss-bude).
# Voraussetzung: vorher `npm run desktop:build` ausgeführt haben.
set -euo pipefail

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd -- "$SCRIPT_DIR/../.." && pwd)"
BINARY="${IMBUSS_BINARY:-$PROJECT_ROOT/src-tauri/target/release/imbuss-bude}"
export IMBUSS_BINARY="$BINARY"

for tool in dbus-run-session python3 Xvfb xvfb-run xauth xdotool scrot prlimit pgrep; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "FEHLER: Benötigtes Werkzeug '$tool' ist nicht installiert." >&2
    exit 1
  fi
done

if [ ! -x "$BINARY" ]; then
  echo "FEHLER: Release-App '$BINARY' fehlt. Zuerst 'npm run desktop:build' im Projektverzeichnis ausführen." >&2
  exit 1
fi

export PYTHONDONTWRITEBYTECODE=1
export GDK_BACKEND=x11 GDK_SCALE=1 WEBKIT_DISABLE_DMABUF_RENDERER=1 LIBGL_ALWAYS_SOFTWARE=1
exec xvfb-run -a -s "-screen 0 1024x768x24 -nolisten tcp" dbus-run-session -- python3 "$SCRIPT_DIR/trading-day.py" "$@"
