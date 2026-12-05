### The text input scrolls and takes the pointer by columns

##### Added

- `zui_kit::text_input::line`: which bytes of a single-line field show
  in a number of columns, keeping the text still under the caret, and
  which byte a column stands for, with each character's width given by
  the backend. Moved from the AURA terminal UI's field drawing.
