#!/usr/bin/env bash
# Run after npm run desktop:build. Keep the gallery separate from test profiles.
set -euo pipefail
cd "$(dirname "$0")/../../.."
output=$(mktemp -d --suffix=-imbuss-hell)
echo "Aufnahmen in $output"
node tests/desktop/capture/run.mjs "$output"
npm run test:desktop -- --group reservation --screenshot-dir "$output"
python3 tests/desktop/capture/index.py "$output"
