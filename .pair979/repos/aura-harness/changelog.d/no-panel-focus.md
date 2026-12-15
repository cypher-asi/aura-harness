### Keys go to the chat input, and the side panels work with the mouse

##### Changed

- No panel is ever selected. Typing, ↑/↓ (the input's lines, then its history), PgUp/PgDn and Enter always work the chat input and the chat, even right after a click on a list. Before, a click on the RECORD panel or a list took the keys, so ↓ moved its highlight while you were typing. With nothing typed, GRAPH, TIME, LOG, a benchmark or its form, and an open workflow's canvas still take their keys; once you type, the input takes them.
- The agents panel, the RECORD panel and the side panel work by click, wheel and right-click. Tab no longer switches panels, Space types a space instead of folding an agent, and the lists' letter keys are gone. Their actions are in each row's right-click menu: WORKFLOWS (open, rename, duplicate, turn on or off, run now, delete), PERMANENT (start, edit, delete), PROCESSES (open agent, show log, kill), REPO (reload, open PR page), BENCH (reload, stop benchmark), TASKS and PLANS (open plan, go to task), TRACE (open in graph), MEMBERS (open chat) and INBOX (fold).
- A panel's border and title bar look the same whichever panel was clicked last. A list lights the row under the pointer, the row whose menu is open, and the row whose view is open over the chat; the agents panel's lists light what is on screen.
- Jumping to a turn's records shows its first record over the chat, and an open memory's history goes back to the MEMORY list from a `← MEMORY` row.

##### Fixed

- HOST's buttons that don't fit on one line go on to the next, instead of being cut off at the panel's edge.
