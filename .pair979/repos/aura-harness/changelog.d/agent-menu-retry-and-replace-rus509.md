### Retry a held agent and replace its machine from its menu

##### Added

- An agent's right-click menu has Retry while the app holds it (on a plan
  limit, a refused sign-in, or a failed turn or start): it goes on now, as
  a coordinator's `manage_members` retry does, on the same
  once-per-10-minutes limit. A notice says whether it was retried.
- Your own idle cloud agent's menu has Replace machine, and `/cloud
  replace` does the same: the agent's machine is destroyed and the agent
  starts on a fresh one, keeping its id, records and owed reports, as a
  coordinator's `cloud_replace` does. It is asked twice, as Destroy
  machine is. It refuses while the machine holds uncommitted files or
  unpushed commits, or can't be read, and lists them in the agent's chat;
  nothing is destroyed then.

##### Changed

- Agent rows say whether the app holds the agent to try again (`held`).
- `UiEvent::CondenseNow` carries a `CondenseRequest`.
