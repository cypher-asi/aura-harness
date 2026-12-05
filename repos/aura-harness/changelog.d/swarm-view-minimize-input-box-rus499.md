### SWARM, the merge runner and the supervisor put the input box away

##### Changed

- The chat panel's SWARM tab no longer shows the message input box under the tree, with an empty area above it. It keeps the box away as the TERMINAL tab does, in the terminal UI and the desktop app: the panel runs down to the footer, the status line stays, and the desktop slides the box down and back on the same motion. Esc goes back to CHAT with the box; typing a character or pasting brings the box back with the text in it; Enter, Backspace and Delete bring it back without sending or changing the draft; PageUp and PageDown still scroll the tree.
- Opening the merge runner's or the supervisor's panel puts the input box away the same way, and it slides back when the panel closes or another agent comes on screen.
- One shared rule (`ChatTab::minimizes_input`, `App::input_minimized`) decides where the box is away, in both front ends.
