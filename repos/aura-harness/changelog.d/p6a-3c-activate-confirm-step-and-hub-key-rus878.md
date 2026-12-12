### `aura cloud activate` asks first, and a cloud hub checks its own key

##### Added

- Before it makes anything, `aura cloud activate` lists the other members
  of your boxd org and the machines that aren't isolated, and asks you to
  confirm. A machine of yours that isn't isolated holds a token that reaches
  your cloud hub's machine. `--yes` confirms without asking, for scripts.
  Declining, or running with no terminal and no `--yes`, stops the run
  before anything changes.
- A cloud hub checks at each start that its own boxd key can't reach its own
  machine. If the key reaches it, or boxd can't say, the hub won't run and
  `hub.log` says why. Activation now also tells the hub its machine's name,
  so a hub activated before this change needs `aura cloud activate` run
  again.
