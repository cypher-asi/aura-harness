#!/bin/sh
# The stub `rustc` the queue_check cases put on `PATH` (stubs.rs says how).
root=$(cd "$(dirname "$0")/.." && pwd)
if [ "$*" = "--print sysroot" ]; then
  if [ -n "$QUEUE_CHECK_STUB_DRIVER" ]; then echo "$root/.stub-sysroot"; else echo "$root/.stub-no-sysroot"; fi
fi
exit 0
