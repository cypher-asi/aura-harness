#!/bin/sh
# The stub `rustup` the queue_check cases put on `PATH` (stubs.rs says how).
case "$1 $2" in
  "target list") [ -n "$QUEUE_CHECK_NO_WASM" ] || echo wasm32-unknown-unknown; exit 0 ;;
  "target add")
    echo "rustup $*" >> "$CARGO_CALLS"
    [ "$QUEUE_CHECK_NO_WASM" != unaddable ]; exit $? ;;
esac
exit 0
