### The to-do drawer and the queued messages scroll under a selection, and a text drag in the queue moves nothing

##### Fixed

- A selection dragged past the top or bottom of the to-do drawer's or the queued messages' entries now scrolls them, an entry a step, and keeps scrolling while the pointer stays there, as the side and Record panels do. What scrolls into view is selected and copied with the rest.
- The to-do drawer keeps its selection when it scrolls, by the wheel or by a held drag, instead of dropping it. The selection stays on its text, the picked first view's rows included.
- In the queued messages, a drag on an entry's text only selects, across entries too; it no longer moves the entry. Entries still move by mouse from their drag handle, the icon column at the left of both of their rows, and by Alt+Up/Down. A click on the text or the handle still opens the entry.
- The to-do drawer no longer leaves a blank gap under its last entry when its entries don't all fit: the next entry fills the room, cut short, and the wheel brings the rest into view. A first view nothing can fill takes only the rows its entries take.
