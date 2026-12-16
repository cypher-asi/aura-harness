### The to-do drawer scrolls, and "Finished to-dos" opens landed merges

##### Fixed

- The TO-DO drawer under the chat now scrolls with the mouse wheel, the touchpad and `Alt+PgUp`/`PgDn` whenever it holds more than fits, in the terminal and the desktop app. Before, it only scrolled once the finished list was open or `+N more` had loaded more, so a long list could only be reached through `+N more`. The drawer keeps its height while it scrolls, `+N more` keeps counting what is out of view, and folding it goes back to its first view. It has no drag scrollbar, like QUEUE.
- A click on "Finished to-dos" (and `Alt+H`, `/todos history`) opens the finished list when what it holds is merges that landed, as in a busy channel with no closed item. Before, the click did nothing. The opened list now starts at its own row even with merges still open above it, and scrolls through all of them.
- A hovered drawer row only changes its fill. New terminal and desktop tests check that no text moves under the pointer, in TO-DO and QUEUE rows, headings and "Finished to-dos". The reported shift did not reproduce on current main.
