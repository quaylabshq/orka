#!/bin/bash
# Fail if the DMG would open as a plain file list instead of the designed install window.
set -euo pipefail

installer=${1:?Expected a .dmg}
mount=$(mktemp -d "${TMPDIR:-/tmp}/orka-installer-check.XXXXXXXX")
hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$mount" "$installer"
trap 'hdiutil detach -quiet "$mount" || hdiutil detach -quiet -force "$mount"; rmdir "$mount"' EXIT

fail() { echo "Installer check failed: $*" >&2; exit 1; }
[[ -f "$mount/.DS_Store" ]] || fail 'missing the Finder layout (.DS_Store)'
[[ -f "$mount/.background.tiff" ]] || fail 'missing the background image'
[[ -d "$mount/Orka.app" ]] || fail 'missing Orka.app'
[[ "$(readlink "$mount/Applications")" == /Applications ]] || fail 'Applications is not a link to /Applications'
visible=$(cd "$mount" && find . -mindepth 1 -maxdepth 1 ! -name '.*' -exec basename {} \; | sort | tr '\n' ' ')
[[ "$visible" == 'Applications Orka.app ' ]] || fail "unexpected visible items: $visible"
echo "Installer check passed: $installer"
