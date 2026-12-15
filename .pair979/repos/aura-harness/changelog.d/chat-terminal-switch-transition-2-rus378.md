### The input box slides out to the terminal and back

##### Changed

- In the desktop app, switching the chat panel between CHAT and TERMINAL no longer jumps. The input box and the rule on its top slide down behind the panel's bottom border on the way to TERMINAL, the rule landing on that border, and rise back into place on the way to CHAT, with the chat or terminal above moving with them. It runs on the shared fold motion (`aura_ui::design::FoldMotion`, 150 ms, cubic ease-out), in an agent's chat, a channel's and a member's.
- Switching again part way turns the box round from where it is; switching agent or resizing mid-way shows the new layout at once. A terminal still switches at once, its layout unchanged.
- `aura-ui-terminal` records where the input box sits each frame (`App::input_slot`, `InputSlot`) for a front end that animates it.
