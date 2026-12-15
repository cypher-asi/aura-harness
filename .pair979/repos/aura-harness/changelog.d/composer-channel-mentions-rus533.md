### Channel mentions with `#` in the composer

##### Added

- Typing `#` in the composer opens the `@` picker on the channels; the
  pick goes in as a `#slug` chip. A sent mention holds the channel's id
  (`[#zode](aura-channel:c1 "Zode release")`), so the chat shows `#zode`
  as a link that opens the channel, agents get its slug, id and name, and
  a renamed or deleted channel never opens the wrong one. A `#` typed
  without a pick (`#123`, headings) stays text. See `docs/cli.md`.
- The mention picker takes the pointer: a move highlights a row, a click
  inserts it, the wheel moves the highlight.
