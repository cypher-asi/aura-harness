#!/usr/bin/env bash
# cloud-boot-smoke.sh: the live smoke check of cloud VM launch
# (docs/cloud-boot/testing.md, section 5), against the deployed Aura API.
#
# Only for the disposable fixture account: its own ZID account and org,
# one slot, no other machines (docs/cloud-boot/README.md, section 9). It
# is never run in CI and never on a real user's account. It launches one
# machine, sleeps and wakes it, destroys it, and checks nothing is left.
#
# Usage, from repos/aura-harness:
#   AURA_SMOKE_ACCOUNT=<fixture ZID identity> scripts/cloud-boot-smoke.sh --sign-in
#   AURA_SMOKE_ACCOUNT=<fixture ZID identity> scripts/cloud-boot-smoke.sh
#
# The sign-in lives in AURA_SMOKE_HOME (default ~/.aura-cloud-boot-smoke),
# never in ~/.aura. Exit 0: passed; 1: a step failed (the launch id is
# printed and the API's sweeper cleans it); 2: refused by a guard.
set -euo pipefail

: "${AURA_SMOKE_ACCOUNT:?set AURA_SMOKE_ACCOUNT to the fixture account ZID identity}"
home="${AURA_SMOKE_HOME:-$HOME/.aura-cloud-boot-smoke}"
user_aura="$HOME/.aura"

case "$(cd "$(dirname "$home")" 2>/dev/null && pwd)/$(basename "$home")/" in
  "$user_aura"/*) echo "refused: AURA_SMOKE_HOME is inside ~/.aura" >&2; exit 2 ;;
esac
mkdir -p "$home"
chmod 700 "$home"
export AURA_SMOKE_HOME="$home"

if [[ "${1:-}" == "--sign-in" ]]; then
  read -r -p "Fixture email: " AURA_SMOKE_EMAIL
  read -r -s -p "Fixture password: " AURA_SMOKE_PASSWORD
  echo
  export AURA_SMOKE_EMAIL AURA_SMOKE_PASSWORD
  exec cargo run --quiet -p aura-engine-cloud --example cloud_boot_smoke -- --sign-in
fi

exec cargo run --quiet -p aura-engine-cloud --example cloud_boot_smoke
