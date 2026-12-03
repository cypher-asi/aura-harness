### Native chat input methods: cancel on ibus, windows off the text row, long compositions wrap

##### Fixed

- X11 with ibus: Escape cancelling a composition left its text drawn in the input, and the next Enter typed a line break instead of sending. An Escape the input method doesn't answer within 150 ms now ends the composition shown, and a committed `\r` acts as Enter (Tab, Backspace, Delete and Escape likewise).
- X11 with ibus: after the first commit, compositions were drawn only in ibus's own window, not in the input. The input method is now started afresh after each commit and after a silent cancel, so every composition shows at the caret.
- X11: the input method's suggestion and candidate windows opened over the line being typed. They now open under the text row (the spot is the caret's bottom, or its top where the screen has no room under it). ibus still puts a candidate list too tall for the room under the caret over the row: XIM gives it no caret height.
- A long composition at the end of the line ran past the input box's right edge and was cut off there. It now wraps with the typed text onto rows of its own, the box grows and scrolls to hold it, and the caret and the candidate window follow it.

##### Changed

- `scripts/ime_check`: the judge finds the input box on the composing frame, skipping the input method's windows, since a long composition now grows the box; `IME_CHECK_SCREEN` and `IME_CHECK_RUST_LOG` set the X11 screen size and the app's log level. The app logs input method events by kind and length at debug.
