### Carbon icons in the chat column

##### Changed

- The chat column draws its icons from `aura_ui::icon::Icon`, so the
  desktop app fills them with IBM Carbon's outlines while a terminal
  keeps its plain glyphs: the queue panel's send now, edit, remove and
  fold toggle, the bench panel's tab close and toggle, the run log's and
  boot console's copy buttons, the to-do drawer's maximize, restore and
  toggle, the inbox mark and the code blocks' copy button.
- In a terminal, Send Now shows `→` (the send icon's glyph) instead of
  `⏎`, and a benchmark tab's close shows `✕` instead of `×`.

##### Added

- `Icon::Subtract`, Carbon's `subtract`, for the fold half of a `+`/`—`
  toggle. It takes `U+10F01B`, after `Icon::User`.

##### Removed

- The desktop's hand-drawn `⤢` and `⤡`, now Carbon's `maximize` and
  `minimize`.
- `aura-desktop`'s `shell/mod.rs` sheds the power menu's exit and the
  session's end to `shell/power.rs`, leaving it room under the 500-line
  limit.
