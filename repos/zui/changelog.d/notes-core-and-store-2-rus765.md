### A multi-line text area

##### Added

- `kit::TextArea`: many lines edited with the keyboard and pointer,
  soft-wrapped at `columns`, scrolled, with undo and redo (typing joins
  one step), find, and decorations its owner gives: styled spans, and
  hidden ranges the caret steps over whole, shown as nothing or as a
  clickable widget. Changes are byte-range `Transaction`s, sent as
  `TextAreaMessage::Edited` and taken in through `TextAreaState::apply`.
  The view builds the rows on screen only. The Notes app's editor.
