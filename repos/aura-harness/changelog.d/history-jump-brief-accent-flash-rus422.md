### History jump: a brief accent flash

##### Changed

- Clicking a message in a channel's HISTORY tab now flashes it in the
  accent with dark text, in place of the muted green band it was left
  with. The whole message flashes (name, time, text and step lines) for
  a split second (`JUMP_FLASH`, two `FOLD`s), then fades back to its
  own look on the desktop; images keep their colours. Clicking again
  starts the flash over. A channel's chat and a member's chat show it
  the same way.
- In the terminal the message is lit in the same accent with dark text
  and cleared after `JUMP_FLASH`, rather than in the gray selection
  colours for 1.2 seconds, and a thumbnail's cells are no longer
  recoloured.
