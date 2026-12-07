### Members' cloud machines kept for the recovery window

##### Added

- A member's cloud machine destroyed without a copy (`/cloud destroy`,
  `/local force`, `cloud_replace`) while its work isn't confirmed saved
  is kept instead for its project's recovery window (`keep_days`, 7 by
  default): renamed `<name>-kept-<id>`, labeled, hibernated, and deleted
  by boxd when the window ends. A keep boxd refuses destroys it as
  before. `keep_machines` in `.aura/checkpoints.toml` (`unsaved`, `all`,
  `none`) chooses which machines are kept.
- `recover_work` lists a member's kept machines and, picked by name,
  saves one's work as the newest checkpoint of the member or another:
  the machine is woken for it and hibernated again.
