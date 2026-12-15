### A working member's row follows the step it is on

##### Added

- While a channel member works, the line under its name says what it is
  doing: the tool it runs (`Read parser.rs`), `Writing` while its reply
  streams, else `Thinking`, between steps too. When a tool's line is too
  wide for the row and the tool has run for a second, the title model
  writes a shorter one, which replaces that step's line only. In Aura
  Desktop the old line slides up out of the row and the new one comes in
  from below; errors, start steps and warnings change in place.
