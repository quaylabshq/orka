#!/bin/bash
# Check that an existing layout file and app directory cannot mask a broken installer.
set -euo pipefail
input=${1:?Expected a checked Orka DMG}
checker="$(dirname "$0")/check-installer.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/orka-test-installer.XXXXXXXX")
mount="$work/mount"
image="$work/test.dmg"
mounted=false
cleanup() {
  if "$mounted"; then
    hdiutil detach -quiet "$mount" || hdiutil detach -quiet -force "$mount" || return 1
  fi
  rm -rf "$work"
}
trap cleanup EXIT

attach() {
  hdiutil attach -quiet -nobrowse -noautoopen -mountpoint "$mount" "$image"
  mounted=true
}
detach() {
  hdiutil detach -quiet "$mount"
  mounted=false
}
expect_rejection() {
  if "$checker" "$image" > "$work/check.log" 2>&1; then
    echo "Installer check accepted the damaged image" >&2
    exit 1
  fi
  grep -F "$1" "$work/check.log" || { cat "$work/check.log" >&2; exit 1; }
}

mkdir "$mount"
hdiutil convert -quiet "$input" -format UDRW -o "$image"
attach
cp "$mount/.DS_Store" "$work/original-layout"
python3 - "$mount/.DS_Store" <<'PY'
from pathlib import Path
import sys

layout = Path(sys.argv[1])
records = layout.read_bytes()
# icvl is the default view, a four-character Finder type in a DS_Store record.
assert records.count(b"icvltypeicnv") == 1
layout.write_bytes(records.replace(b"icvltypeicnv", b"icvltypeNlsv"))
PY
detach
expect_rejection 'Finder must open in icon view'

attach
cp "$work/original-layout" "$mount/.DS_Store"
plutil -replace CFBundleIdentifier -string test.modified "$mount/Orka.app/Contents/Info.plist"
detach
expect_rejection 'mounted Orka.app signature is invalid'
