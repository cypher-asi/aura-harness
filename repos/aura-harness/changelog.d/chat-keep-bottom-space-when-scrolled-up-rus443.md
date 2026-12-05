### The chat keeps its bottom space wherever it is scrolled, scrolls back down after a send, and the input grows with the to-do drawer open

##### Fixed

- The blank row at the bottom of the chat, over the input or the to-do drawer, now stays at every scroll position: at the top, partway and at the end. Before, it was part of what scrolled, so scrolled up the text ran right down to the input and the layout shifted as you scrolled. This applies to the terminal UI and the desktop app; the TERMINAL tab still runs down to its prompt.
- After sending a message, scrolling up and then back down works again. The blank space held open under a message you just sent was trimmed as soon as you scrolled up, so the chat could no longer scroll back down to where it was. That space now stays until the reply fills it or you press End.
- With the to-do drawer open, loaded with more items or maximized, the input now grows with a long message exactly as it does with the drawer closed; the drawer gives up its rows first.
