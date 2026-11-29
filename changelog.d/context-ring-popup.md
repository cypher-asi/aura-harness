### The context ring moves into the input box, with a card on hover

##### Changed

- How full the agent's context window is now shows at the right end of
  the input box as a ring and the share, `◔ 25%`, left of `■ Stop` while
  a turn runs, instead of `◔ 25% context used` in the status line. It
  warns in the same colours from 75% and 90%, and a click on it still
  opens the CONTEXT panel.
- In the desktop window the ring is exact, as in Cursor: a faint circle
  with an arc filled clockwise from the top to the share. Terminals keep
  the quarter glyphs `○ ◔ ◑ ◕ ●`, with the exact share beside them.

##### Added

- The pointer on the ring opens a card above the input box with how full
  the window is (`25% full`, `50.0k / 200k tokens`), the CONTEXT panel's
  stacked bar and the tokens each part takes: the system prompt, tools,
  MCP tools, subagents, skills, memory and messages.
