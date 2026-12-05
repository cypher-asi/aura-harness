### A generative avatar style for members without a picture

##### Added

- A design for the avatars of agents and users with no profile picture:
  a "rule trace", eight steps of a tiny cellular automaton picked by a
  hash of the member's code, drawn as an 8 by 8 grid of bits in the
  theme's grays. The same member always looks the same, close codes
  such as RUS404 and RUS405 look unrelated, and the human's tile is
  inverted and mirror-symmetric so it stands out. The rule, its sizes
  from 104 px down to the terminal's 4 by 2 cells, the quads to draw it
  and the styles considered are in `docs/generative-avatars.md`, with a
  sample sheet in `docs/avatars/sheet.svg` drawn by
  `scripts/avatar_sheet.py`. The app still draws the empty box until
  it is built.
