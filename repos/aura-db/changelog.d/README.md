# aura-db changelog fragments

Each change to `repos/aura-db/` adds one Markdown file here, named after its
branch (`<last part of the branch>.md`), in the same format as the
harness's fragments (`repos/aura-harness/changelog.d/README.md`): a `### `
title, then `##### Added`, `##### Changed` or `##### Fixed` and bullets.
Never edit `repos/aura-db/CHANGELOG.md` by hand; a change to several projects
writes one fragment in each.

At release time, `aura changelog --project aura-db` shows the entries the
fragments make, newest first, and `--write` puts them under
`[Unreleased]` in `repos/aura-db/CHANGELOG.md` and deletes them. `git_ship`
stops a branch that edits `repos/aura-db/CHANGELOG.md` unless it also deletes
aura-db fragments (a release), and `aura changelog --check` fails on an
entry that is both in a fragment and in the changelog.
