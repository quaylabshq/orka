#!/bin/bash
# Build and check the candidate on the output volume before replacing an installer.
set -euo pipefail

app=$(cd "${1:?Expected a bundled Orka.app}" && pwd)
installer=${2:?Expected an output .dmg path}
source "$(dirname "$0")/check-installer.sh"
[[ ! -d "$installer" ]] || { echo "Expected an output file: $installer" >&2; exit 1; }
output_dir=$(cd "$(dirname "$installer")" && pwd)
stage=$(mktemp -d "$output_dir/.orka-installer.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT

prepare_installer_tools "$stage"
"$stage/venv/bin/dmgbuild" -s "$installer_assets/dmg-settings.py" -D app="$app" -D here="$installer_assets" Orka "$stage/Orka.dmg"
check_installer "$stage/Orka.dmg" "$stage"
mv -f "$stage/Orka.dmg" "$installer"
echo "Installer check passed: $installer"
