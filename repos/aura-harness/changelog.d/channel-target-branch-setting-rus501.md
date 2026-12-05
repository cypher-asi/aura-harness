### Channels set their merge target branch

##### Added

- The channel form has a **Target branch** field, under Project. It is
  the branch the channel's merge queue lands on, its members ship to,
  and the local git agent follows. Open the form with the channels
  list's **+**, or right-click a channel and pick **Edit channel…**.
  Leave the field empty to detect the branch; the empty field shows what
  is detected. Saving takes effect at once, with no restart. The
  channel's setting wins over `.aura/merge-queue.toml`. Channels on the
  same repo share its queue: the latest setting wins, and the other
  channel's form says so (docs/target-branch.md).
