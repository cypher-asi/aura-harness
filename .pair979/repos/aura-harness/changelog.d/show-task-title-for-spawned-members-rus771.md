### Members named by their task

##### Changed

- A channel member's row in MEMBERS and ARCHIVED is named by the title of
  its task beside its code (`RUS770 xYOLO label in bottom-left selector`)
  instead of its permanent agent (`rust-engineer`), which the code already
  says. A member with no title yet, as one still starting, falls back on
  its agent; a long title is cut with `…` before the code. The programmed
  rows and INFO's coordinator keep their names.
- The row's second line no longer repeats the title: while the member
  works it shows the step alone (the step/title rotation is gone), and at
  rest `✓ Done`, `Working…` or `Idle`. Archived members say `Done`.
- The active-agents card of a CHANNELS row takes a member's title by the
  same rule as its row, the handed task's title first.
