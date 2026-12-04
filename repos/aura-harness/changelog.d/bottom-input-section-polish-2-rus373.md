### The bottom input section reads shorter, its buttons light like icon buttons, and YOLO opens a menu

##### Added

- The approval level at the left of the footer under the input (`YOLO`,
  `ASK` or `STRICT`) is a button. A click opens a menu of the three
  levels with the current one marked; picking another switches the agent
  to it, as `/approval` does, and the button reads the new level. A pick,
  Escape or a click outside closes the menu. The menu is a reusable
  dropdown (`components::Dropdown`, `App::open_dropdown`) any button can
  open.

##### Changed

- The footer under the chat input shows the thinking level alone: `high`,
  `low`, `off`, or `auto` when each model picks its own, instead of
  `high thinking`.
- Counts take thousands separators through one helper
  (`aura_ui::format::format_count`): the footer's calls (`1,234 calls`),
  both counts in `/cost`, the flow timeline's turns and calls, a reply
  footer's `×1,000` and the paste notice.
- The footer names a Claude model without `Claude `: `Opus 5.5` rather
  than `Claude Opus 5.5` (`aura_ui::format::short_model_label`). Model ids
  and API values are unchanged.
- On the desktop, the footer's `local` switch and context ring light as
  the icon buttons do: the same hover fill, as tall as their box and with
  the same rounded corners, a column either side of their text. They use
  the text-button hover that `+N more` already has; the ring, which the
  window draws itself, shares its box (`shapes::icon::text_button_box`).
  The ring now also takes the pointer and clicks on that column either
  side.

##### Fixed

- The footer counted each ` · ` between its parts as four columns rather
  than three, so it dropped a stat at the end that had room to show.
