### The chat column and the panel chrome use the shared UI components

##### Changed

- Code-block and boot-log copy buttons are the standard copy button. A click shows `✓ Copied` at once in the accent, and the button reverts after two seconds without moving anything beside it. Under the pointer it lights like every other button. Before, it turned the accent on hover and never showed that it had copied.
- The desktop's native chat code copy button shows a check as soon as it copies, then reverts.
- Every fold chevron in the chat is the shared chevron: step groups and steps, boot consoles, the LOG tab, the flow canvas and timeline, the graph and the to-do drawer. The desktop draws them with Carbon's chevron.
- The to-do drawer and the queued-messages panel open with a heading like every other list: the chevron in the icon column, TO-DO or QUEUE in capitals where item names start, then their counts. `+N more`, maximize and the fold toggle are buttons that light under the pointer. A queued message's actions and the benchmark panel's fold toggle are buttons too.
- The panel header's expand, restore, close and scope buttons, the app header's side-panel toggle, and the input's attach and Stop buttons use the shared button.
