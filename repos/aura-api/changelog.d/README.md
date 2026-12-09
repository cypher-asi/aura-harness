# aura-api changelog fragments

Each change to `repos/aura-api/` adds one Markdown file here, named after
its branch (`<last part of the branch>.md`), in the same format as the
harness's fragments (`repos/aura-harness/changelog.d/README.md`): a `### `
title, then `##### Added`, `##### Changed` or `##### Fixed` and bullets.
Never edit `repos/aura-api/CHANGELOG.md` by hand; a change to several
projects writes one fragment in each.

At release time, `aura changelog --project aura-api` shows the entries the
fragments make, newest first, and `--write` puts them under `[Unreleased]`
in `repos/aura-api/CHANGELOG.md` and deletes them.
