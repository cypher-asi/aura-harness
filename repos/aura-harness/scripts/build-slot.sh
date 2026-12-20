#!/usr/bin/env bash
# build-slot.sh: one of this computer's build slots for a script that
# builds, so Aura's builds (agents' cargo commands, the merge queue's
# local checks, the app's cloud build, these scripts) run a few at a
# time. The slots are the ones the app takes
# (crates/exec/aura-exec-traits/src/build_slots.rs): an exclusive lock on
# slot-<n>.lock in ~/.aura/build-slots.
#
# Source it and call take_build_slot before building:
#   . "$(dirname "${BASH_SOURCE[0]}")/build-slot.sh"
#   take_build_slot
#
# The slot is held on file descriptor 9 until the script and everything
# it started have ended. It waits up to 10 minutes for a slot, then
# builds anyway. Nothing is taken when the caller already holds a slot
# (AURA_BUILD_SLOT), when AURA_BUILD_SLOTS=0, or without flock(1).
#
# AURA_BUILD_SLOTS      builds at once (default 2; 0: no cap)
# AURA_BUILD_SLOTS_DIR  the folder of the lock files

take_build_slot() {
  [ -z "${AURA_BUILD_SLOT:-}" ] || return 0
  local limit="${AURA_BUILD_SLOTS:-2}"
  case "$limit" in '' | *[!0-9]*) limit=2 ;; esac
  [ "$limit" -gt 0 ] || return 0
  command -v flock >/dev/null || return 0
  local dir="${AURA_BUILD_SLOTS_DIR:-$HOME/.aura/build-slots}"
  mkdir -p "$dir" 2>/dev/null && [ -w "$dir" ] || return 0
  local waited=0 slot
  while [ "$waited" -lt 600 ]; do
    for slot in $(seq 1 "$limit"); do
      exec 9>>"$dir/slot-$slot.lock"
      if flock -n 9; then
        export AURA_BUILD_SLOT=1
        return 0
      fi
      exec 9>&-
    done
    [ "$waited" -gt 0 ] || echo "waiting for a build slot ($limit at a time, AURA_BUILD_SLOTS)" >&2
    sleep 1
    waited=$((waited + 1))
  done
  echo "no build slot came free in 10 minutes; building anyway" >&2
  export AURA_BUILD_SLOT=1
}
