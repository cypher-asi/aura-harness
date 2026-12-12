#!/bin/sh
# The stub clippy driver in the stub `rustc`'s sysroot (stubs.rs says how).
case "$CLIPPY_ARGS" in
  *-D__CLIPPY_HACKERY__warnings__CLIPPY_HACKERY__*)
    if [ "$QUEUE_CHECK_STUB_DRIVER" != lax ]; then
      echo "error: writing \`&Vec\` instead of \`&[_]\` involves a new object where a slice will do"
      echo "  = help: to override \`-D warnings\` add \`#[allow(clippy::ptr_arg)]\`"
      exit 1
    fi ;;
esac
exit 0
