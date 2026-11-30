#!/bin/bash
# Check the contents of the mounted image before it can replace a release artifact.
set -euo pipefail

installer_assets=$(cd "$(dirname "${BASH_SOURCE[0]}")/../apps/mac/installer" && pwd)

prepare_installer_tools() {
  python3 -m venv "$1/venv"
  "$1/venv/bin/python" -m pip install --quiet --disable-pip-version-check --no-deps \
    --require-hashes -r "$installer_assets/requirements.txt"
}

check_installer() (
  installer=$1
  stage=$2
  mount=$(mktemp -d "${TMPDIR:-/tmp}/orka-installer-mount.XXXXXXXX")
  attached=false
  cleanup_mount() {
    status=$?
    if [[ "$attached" == true ]]; then
      hdiutil detach -quiet "$mount" || hdiutil detach -quiet -force "$mount" || exit 1
    fi
    rmdir "$mount" || exit 1
    exit "$status"
  }
  trap cleanup_mount EXIT
  hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$mount" "$installer"
  attached=true

  fail() { echo "Installer check failed: $*" >&2; exit 1; }
  [[ -f "$mount/.DS_Store" && ! -L "$mount/.DS_Store" ]] || fail 'missing the Finder layout (.DS_Store)'
  [[ -f "$mount/.background.tiff" && ! -L "$mount/.background.tiff" ]] || fail 'missing the background image'
  [[ -d "$mount/Orka.app" && ! -L "$mount/Orka.app" ]] || fail 'missing Orka.app'
  [[ "$(readlink "$mount/Applications")" == /Applications ]] || fail 'Applications is not a link to /Applications'
  visible=("$mount"/*)
  [[ ${#visible[@]} == 2 ]] || fail 'expected exactly Orka.app and Applications'
  codesign --verify --deep --strict "$mount/Orka.app" || fail 'the mounted Orka.app signature is invalid'

  if [[ ! -x "$stage/venv/bin/python" ]]; then
    prepare_installer_tools "$stage"
  fi
  "$stage/venv/bin/python" "$installer_assets/check-layout.py" "$mount"
)

if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
  installer=${1:?Expected a .dmg}
  stage=$(mktemp -d "${TMPDIR:-/tmp}/orka-installer-check.XXXXXXXX")
  trap 'rm -rf "$stage"' EXIT
  check_installer "$installer" "$stage"
  echo "Installer check passed: $installer"
fi
