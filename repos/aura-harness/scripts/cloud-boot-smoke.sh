#!/usr/bin/env bash
# cloud-boot-smoke.sh: the live smoke check of cloud VM launch
# (docs/cloud-boot/testing.md, section 5), against the deployed Aura API.
#
# It runs on your own account, signed in as the Aura app is: sign in in
# the app, then run it. The account may already have machines; they are
# listed and left alone. It launches one new machine for a throwaway
# member, checks the node, sleeps and wakes it, destroys it, and checks it
# is gone. Never run in CI.
#
# Usage, from repos/aura-harness:
#   scripts/cloud-boot-smoke.sh
#
# Optional: AURA_SMOKE_ACCOUNT=<ZID identity> refuses to run as anyone
# else. AURA_SMOKE_HOME=<folder> signs in from a dedicated folder instead
# of ~/.aura (sign it in first with --sign-in).
#
# Exit 0: passed; 1: a step failed (it says what, if anything, is left);
# 2: refused by a guard before anything was asked.
set -euo pipefail

if [[ -n "${AURA_SMOKE_HOME:-}" ]]; then
  home="$AURA_SMOKE_HOME"
  user_aura="$HOME/.aura"
  case "$(cd "$(dirname "$home")" 2>/dev/null && pwd)/$(basename "$home")/" in
    "$user_aura"/*) echo "refused: AURA_SMOKE_HOME is inside ~/.aura; leave it unset to use the app's sign-in" >&2; exit 2 ;;
  esac
  mkdir -p "$home"
  chmod 700 "$home"
  export AURA_SMOKE_HOME="$home"
fi

# The example is built first: one of this computer's builds.
# shellcheck source=scripts/build-slot.sh
. "$(dirname "${BASH_SOURCE[0]}")/build-slot.sh"

if [[ "${1:-}" == "--sign-in" ]]; then
  if [[ -z "${AURA_SMOKE_HOME:-}" ]]; then
    echo "refused: --sign-in is only for a dedicated AURA_SMOKE_HOME; otherwise sign in in the Aura app" >&2
    exit 2
  fi
  read -r -p "Email: " AURA_SMOKE_EMAIL
  read -r -s -p "Password: " AURA_SMOKE_PASSWORD
  echo
  export AURA_SMOKE_EMAIL AURA_SMOKE_PASSWORD
  take_build_slot
  exec cargo run --quiet -p aura-engine-cloud --example cloud_boot_smoke -- --sign-in
fi

take_build_slot
exec cargo run --quiet -p aura-engine-cloud --example cloud_boot_smoke
