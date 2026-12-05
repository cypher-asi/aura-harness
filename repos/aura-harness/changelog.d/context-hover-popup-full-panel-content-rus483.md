### The context card shows the whole CONTEXT panel

##### Changed

- Pointing at the context ring opens a card with everything the CONTEXT panel shows: the ring and share at the top, what is used and how it was counted, the stacked bar, every part with its tokens and share (free space included) and the project instructions. The card and the panel draw from the same code, so they always match, and the card updates live as the context changes.
- The card stays open while the pointer moves onto it. The wheel over it scrolls it when it is taller than the room above the ring, with a scrollbar on its right border, and a click on it opens the panel. The chat, the input and the stop button under it no longer react to the pointer there.
- The desktop app shows the same card as the terminal, painted with the other popups, instead of a shorter card of its own. `ContextIndicator` loses `summary_left`, `summary_right` and `parts`, and `ContextShare` is gone.
