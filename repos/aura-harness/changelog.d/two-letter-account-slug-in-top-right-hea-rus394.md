### Two-letter account slug in the top-right header

##### Changed

- The top right of the header (the terminal's header row and the
  desktop's title bar) now reads the model, its thinking level and a
  two-letter slug for the account serving the model, for example
  `● Sonnet 4.6 · auto · CM`, instead of the account's long label
  (`CLAUDE MAX 20X`, `OPENROUTER`, `alice (zOS)`). The slug is in the
  same secondary gray as the model. The full plan names and the zOS user
  are still listed in Profile and Settings.
- One mapping in `aura_ui::account_slug` gives each account its slug:
  `CM` Claude Max, `CP` Claude Pro, `CT` Claude Team, `CE` Claude
  Enterprise, `CL` Claude with no known tier or several tiers, `CG` ChatGPT,
  `OR` OpenRouter, `ZO` zOS, `LO` signed out. An account it doesn't know
  takes the initials of its first two words, or the first two letters of
  a one-word name, and `??` when there are no letters to use.
