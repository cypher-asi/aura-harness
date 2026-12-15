#!/bin/sh
# The stub `cargo` the queue_check cases put on `PATH` (mod.rs says how).
case "$1" in
  tree)
    [ -f .members ] || exit 101
    case " $* " in *" --depth 0 "*) cat .members; exit 0 ;; esac
    prev=
    for a in "$@"; do
      if [ "$prev" = -i ]; then
        echo "$a v0.1.0"
        grep "^$a " .dependents 2>/dev/null | cut -d' ' -f2- | tr ' ' '\n'
      fi
      prev=$a
    done
    exit 0 ;;
  nextest) if [ "$2" = --version ]; then [ -n "$QUEUE_CHECK_STUB_NEXTEST" ]; exit $?; fi ;;
  fmt)
    [ -n "$QUEUE_CHECK_NO_RUSTFMT" ] && { echo "error: no such command: \`fmt\`" >&2; exit 101; }
    [ -n "$QUEUE_CHECK_REAL_FMT" ] && { export PATH="${PATH#*:}"; exec cargo "$@"; }
    exit 0 ;;
  clippy)
    if [ "$2" = --version ]; then [ -z "$QUEUE_CHECK_NO_CLIPPY" ]; exit $?; fi
    if [ -n "$QUEUE_CHECK_CLIPPY_WARNS" ]; then
      echo "$@" >> "$CARGO_CALLS"
      echo "error: this \`if\` has identical blocks"
      echo "error: could not compile \`app\` (lib) due to 1 previous error"
      exit 101
    fi
    [ -n "$QUEUE_CHECK_RECORD_CLIPPY" ] || exit 0 ;;
  binstall)
    if [ "$2" = -V ]; then [ -n "$QUEUE_CHECK_STUB_BINSTALL" ]; exit $?; fi
    echo "$@" >> "$CARGO_CALLS"
    [ -z "$QUEUE_CHECK_BINSTALL_WORKS" ] || touch "$QUEUE_CHECK_BINSTALL_WORKS"
    exit 0 ;;
  machete|deny|hakari)
    if [ "$2" = --version ]; then
      [ "$1" != "$QUEUE_CHECK_NO_POLICY_TOOL" ] || [ -f "${QUEUE_CHECK_BINSTALL_WORKS:-/nonexistent}" ]
      exit $?
    fi
    [ -z "$QUEUE_CHECK_RECORD_POLICY" ] || echo "$@" >> "$CARGO_CALLS"
    if [ "$1" = "$QUEUE_CHECK_POLICY_FAILS" ]; then echo "error: $1 found a problem"; exit 1; fi
    exit 0 ;;
  build)
    if [ -n "$QUEUE_CHECK_FAIL_ONCE" ] && [ -f "$QUEUE_CHECK_FAIL_ONCE" ]; then
      echo "$@" >> "$CARGO_CALLS"; cat "$QUEUE_CHECK_FAIL_ONCE"; rm -f "$QUEUE_CHECK_FAIL_ONCE"; exit 101
    fi ;;
esac
echo "$@" >> "$CARGO_CALLS"
[ -z "$CARGO_DB_URLS" ] || echo "${AURA_DB_TEST_URL:-unset} ${DATABASE_URL:-unset}" >> "$CARGO_DB_URLS"
