### The bottom input section reads shorter and its buttons light like icon buttons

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
