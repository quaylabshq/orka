#!/bin/bash
# Build the Orka DMG with its Finder window layout, then check the result.
set -euo pipefail

app=${1:?Expected a bundled Orka.app}
installer=${2:?Expected an output .dmg path}
root=$(cd "$(dirname "$0")/.." && pwd)
assets="$root/apps/mac/installer"
tools=$(mktemp -d "${TMPDIR:-/tmp}/orka-installer.XXXXXXXX")
trap 'rm -rf "$tools"' EXIT

# dmgbuild writes Finder's layout file directly, so no Finder session is needed on CI.
python3 -m venv "$tools/venv"
"$tools/venv/bin/pip" install --quiet --disable-pip-version-check --no-deps --require-hashes -r "$assets/requirements.txt"
rm -f "$installer"
"$tools/venv/bin/dmgbuild" -s "$assets/dmg-settings.py" -D app="$app" -D here="$assets" Orka "$installer"
"$root/scripts/check-installer.sh" "$installer"
