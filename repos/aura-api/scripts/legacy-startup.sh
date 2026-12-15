#!/usr/bin/env bash
# Replay an API test exchange in the last pre-migration desktop client.
set -euo pipefail
cd "$(dirname "$0")/.."
api=$PWD
legacy=19a41e51c87a14f9affb01ddcf98af114859073f # d81d14fa9^
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export AURA_TEST_LEGACY_EXCHANGE="$work/exchange.json"
export NO_PROXY=127.0.0.1,localhost no_proxy=127.0.0.1,localhost

git -C ../.. archive "$legacy" repos/{aura-harness,aura-api,aura-db,zui} | tar -x -C "$work"
cargo test --locked -p aura-api --test it export_legacy_startup_exchange -- --ignored
test -s "$AURA_TEST_LEGACY_EXCHANGE"

cd "$work/repos/aura-harness"
git apply "$api/scripts/legacy-startup.patch"
tests=managed::provision_tests
cargo test --locked -p aura-engine-cloud --lib -- --exact \
    "$tests::managed_failed_probe_discards_the_slot_without_publishing_it" \
    "$tests::managed_publishes_the_ready_claim_only_after_probe_cleanup" | tee "$work/result"
# A stale libtest filter must not silently turn this check green.
grep -q 'test result: ok. 2 passed;' "$work/result"
