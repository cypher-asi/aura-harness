### Selecting panel text no longer moves it, and a drag past a panel's edge scrolls it

##### Fixed

- Selecting text in QUEUE, or in any other list of the side and Record panels, no longer changes what is under it. A press on a row or a link used to click it at once: it moved the list's highlight (so the list scrolled to it), opened the merge, record or file over the chat, and dropped the selection it had just started. Now the row or link clicks when the button comes up on the cell it went down on, as the to-do drawer and the queued messages already did. A drag only selects. Tabs, buttons and day or fold headings still act on the press.
- What is lit under the press, the row's fill, a link's underline and QUEUE's time shown in full, stays lit while the drag selects.
- In the desktop window, a panel row's words, and prose rows, stay in the proportional face under a partial selection instead of jumping to the monospace grid. A selection's edge inside a word no longer moves the glyphs after it, and the place where long text is cut with `…` stays put. The highlight is filled behind the selected glyphs where they are set.
- A selection dragged past the top or bottom of a side or Record panel's rows that overflow (QUEUE included) now scrolls them, and keeps scrolling while the pointer stays there.
