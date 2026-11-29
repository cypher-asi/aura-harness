# The gateway's changelog fragments

The gateway keeps its own changelog, in `repos/aura-gateway/CHANGELOG.md`. A change
to the gateway adds one fragment here, named after the branch's last
segment (`aura/fix-kimi-rus12` writes `repos/aura-gateway/changelog.d/fix-kimi-rus12.md`),
in the same format as the harness's fragments (`changelog.d/README.md`).
A branch that changes both projects writes one fragment in each.

At release time, `aura changelog --project gateway` shows the entries
the fragments make, newest first, and `--write` puts them at the top of
`[Unreleased]` in `repos/aura-gateway/CHANGELOG.md` and deletes them; commit both in
one commit. It never touches the harness's changelog.

An entry lives in one place: `aura changelog --check` and the gateway's
test (`crates/core/tests/it/changelog.rs`) fail when a fragment's `### `
title is also under `[Unreleased]` in `repos/aura-gateway/CHANGELOG.md`. `git_ship`
stops a branch that edits `repos/aura-gateway/CHANGELOG.md` unless it also deletes
gateway fragments (a release).
