### Tool rows in the chat are spaced like its text

##### Changed

- A message that opens with tool rows (`▸ Explored 4 files`, a lone step, a diff or a boot console) now leaves one blank line between the author's name and the first row. This is the same gap the rows already had from text before and after them and from the turn's footer, so they no longer sit jammed under the name. The terminal chat and the desktop's native chat both show the gap.
- Tool rows now start at the text's left edge instead of two columns in. A group's steps and its `N steps` line now line up under the summary's label.
- The gap is a design-system token, `aura_ui::design::MESSAGE_GAP_ROWS`, which the gap between chat messages now uses too.
