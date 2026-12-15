### QUEUE: the "Merges into main" row carries the queue's state and buttons

##### Changed

- QUEUE's `Merges into main` row is a list row's height on the desktop (27 px at the default font, before 36), and the first day's heading starts right under it. The row heads its entries' band (`App::list_items_led`, `ListPitch::fit_led`): its first row is one of the band's `heads`, painted a single-line row tall as list headings are, and the entries fill the rest.
- Holding, resuming and clearing the queue are icon buttons at the row's right end: pause (`⏸`) holds, play (`▶`) resumes a held queue, and the trash can (`⌫`), shown while there are finished merges, clears the history after a `y`. Before, `Hold the queue`, `Resume the queue` and `Clear the history` were labelled buttons on lines of their own between the row and the first day.
- A broken target shows on the row: a red dot in its icon column, `broken` in red before the buttons (left out in a panel too narrow for it), and the reason in the row's muted detail. `Held by …` is the detail too (`held by COO2`). Before, both were sections under the row.
- "History cleared by …" shows only while the queue lists no merge, under the row and above where merges come from; an empty queue is one plain list, the row then that note.

##### Added

- `Icon::Pause`, `Icon::Play` and `Icon::TrashCan`, IBM Carbon's `pause`, `play` and `trash-can` (U+10F020 to U+10F022, appended so no codepoint moves).
