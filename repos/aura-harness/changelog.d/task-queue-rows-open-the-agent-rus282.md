### Channel to-do rows open the member doing them

##### Fixed

- Clicking a row of a channel's to-do drawer (the active task queue above
  the input) opens the member doing it, the same way its MEMBERS row does:
  the row is highlighted and the member's chat shows. A member already on
  screen just keeps its chat, with no "already open" notice, and archived
  members open too. TASKS rows in a channel work the same way.
- A coordinator's to-dos now name the member's code (`RUS282`) instead of
  the role it was started from (`rust-engineer`), which several members
  can share. The code is read from the `assign` result, both live and
  when a conversation is resumed.
- Only rows whose agent can be opened light up under the pointer. A row
  given to no agent, or to a role two members share, doesn't light up
  and opens nothing. `+N more`, `Show less` and the header toggle keep
  their own behaviour.
