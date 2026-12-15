### Plan cards follow their plan live

##### Fixed

- A plan card in the chat ticks its steps off as the plan moves: its
  marks show the steps done and the one under way, from the plan row
  under the chat and the TASKS panel's copy, without reopening the chat.
  They used to stay as the `create_plan` call wrote them, unchecked.
- A cloud member that writes its plan and builds it in the same turn has
  its plan row count its steps (`1/5`, `2/5`, ...) from the moment the
  plan is saved. The row used to read the machine's plan file, which
  nothing updates, and sat at `0/5` until the member shipped, or followed
  the plan of its previous task.

##### Changed

- The desktop plan card sits on the chat's own background and sets its
  label, title and overview in the list's text style and size, as the
  plan row, the to-do drawer and TASKS do, instead of a lighter card fill
  and one-off text sizes.
