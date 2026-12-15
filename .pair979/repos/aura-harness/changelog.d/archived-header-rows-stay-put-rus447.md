### Opening ARCHIVED in MEMBERS no longer moves the rows above it

##### Fixed

- Clicking a channel's ARCHIVED header (or ACTIVE, or an archived day) leaves everything above it where it was, whether the archived list fits or grows long enough for the scroll bar to appear, and again when it closes. Before, in the desktop app every row from ACTIVE down was painted a few pixels higher as the day headings came in, and the list jumped to the top or scrolled down when an archived member was highlighted.
- MEMBERS rows keep their height when headings come or go below them. A row that would only partly fit at the panel's foot is left out rather than shown cut, and scrolling still brings every member into view.
