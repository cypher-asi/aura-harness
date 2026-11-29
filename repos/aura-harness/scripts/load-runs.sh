#!/usr/bin/env bash
# Run the load harness on builds against each other, interleaved, and
# compare them.
#
#   scripts/load-runs.sh main .
#   AURA_LOAD_CONTENT=all AURA_LOAD_BURN=16 scripts/load-runs.sh 6efec7acd main
#   scripts/load-runs.sh main+AURA_RUNTIME_NICE=5 main+AURA_RUNTIME_NICE=7
#   scripts/load-runs.sh --compare target/load/runs-<time>/runs.tsv
#
# Each argument is a build: a commit, or `.` for this checkout as it is,
# uncommitted changes and all, followed by `+NAME=value` settings for its
# runs if wanted. Each commit is checked out once, in a detached worktree
# under the repository's .worktrees/, and each build's harness is compiled
# once (--profile cloud-dev). Every build goes to one target directory,
# $CARGO_TARGET_DIR or this checkout's target/, so they share their
# compiled dependencies; cargo keeps each checkout's own crates apart by
# their path.
#
# The runs go in rounds, A B C, A B C, ..., each in a fresh process, so no
# run starts with what another left in memory (the store of highlighted
# code, warm threads), and with a pause before each, so the machine is
# back to where it was. Before and after each run it notes the platform
# profile, whether the laptop is on mains power, the mean clock of the
# performance and the efficiency cores, the hottest thermal zone and the
# load average. At the end it prints each build's median and range of
# every number and, for each build after the first, whether it is better,
# worse or the same by the rule in docs/performance.md ("Comparing runs").
#
# LOAD_ROUNDS (5), LOAD_SECS (30) and LOAD_PAUSE (30, seconds) set the
# rounds, the measured span and the pause; LOAD_OUT is the folder for the
# runs' logs and their table (target/load/runs-<time>). AURA_LOAD_AGENTS
# (200), AURA_LOAD_CONTENT, AURA_LOAD_BURN and the harness's other
# settings go to every run as they are set.
set -euo pipefail

rounds=${LOAD_ROUNDS:-5}
secs=${LOAD_SECS:-30}
pause=${LOAD_PAUSE:-30}
here=$(git rev-parse --show-toplevel)
repo=$(cd "$(git rev-parse --git-common-dir)/.." && pwd)
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$here/target}
harness=crates/surface/aura-app

# The fields of a run's line, as the harness writes them (FIELDS in
# crates/surface/aura-app/src/event_loop/tests/load/summary.rs, whose tests
# check this line).
fields=(build agents content burn nice secs probe_p50 probe_p99 probe_max loop_busy frames frame_p99 frame_max key_p50 key_p99 key_max stall frames_over_8ms frames_over_16ms keys_over_16ms rss_mib ui_ecore_pct)
machine_fields=(profile mains pcore_mhz ecore_mhz temp_c load1)

# checkout COMMIT: print the folder of a detached worktree of COMMIT, made
# the first time.
checkout() {
  local hash dir
  hash=$(git rev-parse --verify --quiet "$1^{commit}") || {
    echo "no commit $1" >&2
    return 1
  }
  dir=$repo/.worktrees/load-${hash:0:12}
  [ -d "$dir" ] || git worktree add --detach --quiet "$dir" "$hash" >&2
  echo "$dir"
}

# build DIR: compile the harness in DIR and print its test binary.
build() {
  (cd "$1" && cargo test --profile cloud-dev -p aura-app --lib --no-run \
    --message-format=json-render-diagnostics) |
    grep '"name":"aura_app"' | grep '"test":true' |
    sed -n 's/.*"executable":"\([^"]*\)".*/\1/p' | tail -n 1
}

# expand LIST: the CPUs a list like 0-3,6 names, one a line.
expand() {
  local part
  for part in ${1//,/ }; do seq "${part%-*}" "${part#*-}"; done
}

# mean_mhz KIND: the mean clock of the CPUs of one kind (cpu_core or
# cpu_atom), or of every CPU on a machine with one kind.
mean_mhz() {
  local list cpu khz total=0 count=0
  if [ -r "/sys/devices/$1/cpus" ]; then
    list=$(cat "/sys/devices/$1/cpus")
  elif [ "$1" = cpu_core ]; then
    list=$(cat /sys/devices/system/cpu/online)
  else
    echo -
    return
  fi
  for cpu in $(expand "$list"); do
    khz=$(cat "/sys/devices/system/cpu/cpu$cpu/cpufreq/scaling_cur_freq" 2>/dev/null) || continue
    total=$((total + khz))
    count=$((count + 1))
  done
  if [ "$count" -gt 0 ]; then echo $((total / count / 1000)); else echo -; fi
}

# machine: what the machine is doing, as machine_fields, tab-separated.
machine() {
  local profile mains=0 supply hottest=0 zone temp
  profile=$(cat /sys/firmware/acpi/platform_profile 2>/dev/null || echo -)
  for supply in /sys/class/power_supply/*; do
    [ "$(cat "$supply/type" 2>/dev/null)" = Battery ] && continue
    [ "$(cat "$supply/online" 2>/dev/null)" = 1 ] && mains=1
  done
  for zone in /sys/class/thermal/thermal_zone*/temp; do
    temp=$(cat "$zone" 2>/dev/null) || continue
    [ "$temp" -gt "$hottest" ] 2>/dev/null && hottest=$temp
  done
  printf '%s\t%s\t%s\t%s\t%s\t%s' "$profile" "$mains" "$(mean_mhz cpu_core)" \
    "$(mean_mhz cpu_atom)" $((hottest / 1000)) "$(cut -d' ' -f1 /proc/loadavg)"
}

# from_table LABEL NICE LOG: a run's line read from the table in LOG, for a
# build from before the harness wrote lines of its own. Those builds print
# no counts over a limit, so those are -.
from_table() {
  awk -v build="$1" -v nice="$2" -v secs="$secs" '
    /^=== N = / {
      agents = $4
      content = $0; sub(/^[^(]*\(/, "", content); sub(/, [0-9]+ busy processes\).*$/, "", content)
      burn = $0; sub(/ busy processes\).*$/, "", burn); sub(/.*, /, "", burn)
      busy = $0; sub(/.*event loop busy /, "", busy); sub(/%.*/, "", busy)
    }
    /^  probe wait / { p50 = $5; p99 = $7; pmax = $8 }
    /^  render / { frames = $2; f99 = $6; fmax = $7 }
    /^  key to frame / { k50 = $6; k99 = $8; kmax = $9 }
    /longest UI stall/ { stall = $0; sub(/.*longest UI stall /, "", stall); sub(/ ms.*/, "", stall) }
    /^memory: resident/ { rss = $6 }
    END {
      printf "%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t%s\t-\t-\t-\t%s\t-\n",
        build, agents, content, burn, nice, secs, p50, p99, pmax, busy, frames, f99, fmax,
        k50, k99, kmax, stall, rss
    }' "$3"
}

# compare RUNS: each build's median and range in the runs' file RUNS, by
# this checkout's harness.
compare() {
  (cd "${dir_of[.]}/$harness" &&
    AURA_LOAD_RUNS="$1" "${exe_of[.]}" load::summary::the_runs_compared \
      --ignored --nocapture --test-threads=1) |
    sed '/^running [0-9]* test/d; /^test .*\.\.\. *$/d; /^ok$/d; /^test result:/d; /^$/d'
}

# run SPEC ROUND: one run of SPEC, its line added to the runs' file.
run() {
  local spec=$1 commit part nice log summary before after line
  local -a parts=() settings=()
  commit=${spec%%+*}
  IFS=+ read -r -a parts <<<"${spec#"$commit"}"
  for part in "${parts[@]}"; do [ -n "$part" ] && settings+=("$part"); done
  nice=${AURA_RUNTIME_NICE:--}
  for part in "${settings[@]}"; do [[ $part == AURA_RUNTIME_NICE=* ]] && nice=${part#*=}; done
  log=$out/$2-$(printf '%s' "${spec/#./this}" | tr -c 'A-Za-z0-9._=-' _).log
  summary=$(mktemp)
  before=$(machine)
  if ! (cd "${dir_of[$commit]}/$harness" &&
    env AURA_LOAD_AGENTS="${AURA_LOAD_AGENTS:-200}" AURA_LOAD_SECS="$secs" \
      AURA_LOAD_BUILD="$spec" AURA_LOAD_SUMMARY="$summary" "${settings[@]}" \
      "${exe_of[$commit]}" load::the_app_with_many_agents --ignored --nocapture) >"$log" 2>&1; then
    echo "== $spec failed in round $2; see $log" >&2
    rm -f "$summary"
    return
  fi
  after=$(machine)
  if [ -s "$summary" ]; then line=$(tail -n 1 "$summary"); else line=$(from_table "$spec" "$nice" "$log"); fi
  rm -f "$summary"
  printf '%s\t%s\t%s\n' "$line" "$before" "$after" >>"$runs"
}

declare -A dir_of=() exe_of=()

# prepare SPEC...: check out and build each commit the builds name, and this
# checkout, which compares the runs.
prepare() {
  local spec commit dir exe
  for spec in "$@" .; do
    commit=${spec%%+*}
    [ -n "${exe_of[$commit]:-}" ] && continue
    if [ "$commit" = . ]; then dir=$here; else dir=$(checkout "$commit"); fi
    echo "== building $commit in $dir" >&2
    exe=$(build "$dir") || true
    if [ -z "$exe" ]; then
      echo "no harness binary for $commit" >&2
      exit 1
    fi
    dir_of[$commit]=$dir
    exe_of[$commit]=$exe
  done
}

# Bash reads a script as it runs it, so a batch run from the top level
# breaks when this file is edited during it. Bash reads all of main before
# calling it, and the exit beside the call keeps it from reading on.
main() {
  if [ $# -eq 0 ]; then
    sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'
    exit 2
  fi
  if [ "$1" = --compare ]; then
    prepare
    compare "$(realpath "$2")"
    exit
  fi

  specs=("$@")
  prepare "${specs[@]}"
  out=${LOAD_OUT:-$CARGO_TARGET_DIR/load/runs-$(date +%Y%m%d-%H%M%S)}
  runs=$out/runs.tsv
  mkdir -p "$out"
  header=$(IFS=$'\t' && echo "${fields[*]}")
  for when in before after; do
    for name in "${machine_fields[@]}"; do header+=$'\t'"${name}_$when"; done
  done
  echo "$header" >"$runs"

  total=$((rounds * ${#specs[@]}))
  echo "== $total runs of $secs s, $pause s apart, about $((total * (secs + pause + 15) / 60)) minutes; logs in $out" >&2
  at=0
  for round in $(seq 1 "$rounds"); do
    for spec in "${specs[@]}"; do
      [ "$at" -gt 0 ] && sleep "$pause"
      at=$((at + 1))
      echo "== run $at of $total: $spec, round $round" >&2
      run "$spec" "$round"
    done
  done
  compare "$runs" | tee "$out/compared.txt"
}

main "$@"; exit
