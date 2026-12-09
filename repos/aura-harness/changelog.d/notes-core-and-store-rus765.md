### Notes: the core and the file store

##### Added

- `aura-core-notes`: the Notes app's data and pure logic, rebuilt from
  textcat. Note paths that can't leave their root, file kinds and line
  endings that round-trip, dated names renamed once from the first line,
  `#topic`/`@person`/`[[file]]` mentions and inert `@agent:` directives
  (with table-driven fixtures), the line Markdown scanner with the outline
  and live preview's hidden ranges, list and wrap commands, the sidekick's
  `str_replace`/`replace_all`/`append` edits, a line three-way merge and
  textcat's autosave schedule (`docs/notes.md`).
