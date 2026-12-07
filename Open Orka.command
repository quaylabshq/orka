#!/bin/zsh
set -eu
orka_root="${0:A:h}"
export PATH="$HOME/.cargo/bin:$PATH"
export PATH="$HOME/.bun/bin:$PATH"
if ! command -v bun >/dev/null 2>&1; then
  print 'bun is required. Run scripts/install-bun.sh ~/.bun/bin, then run this launcher again.'
  read '?Press Return to close.'
  exit 1
fi
cd "$orka_root"
exec bun run dev:profile -- "$@"
