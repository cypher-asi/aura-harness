### Subagents that edit different files work side by side

##### Changed

- A `task` call can list the `paths` its subagent changes, and a call
  that does a todo listing `paths` takes those. Subagents that edit
  files now run side by side when their paths share no file. Before,
  every subagent that edits waited for the one before it in the same
  workspace ("Queued: another agent is editing this workspace"). One
  without paths still has the workspace to itself, and a queued one
  now names the agent it waits for.
- A subagent that changed files outside the paths it claimed says so in
  its result.
- Channel members are told to split their own todo list this way: give
  pieces that change different files their `paths`, send them to
  subagents in one response with narrow checks, and keep the shared
  types, the full checks and the ship for themselves. The main agent's
  coordinating and Gate lead rules mention `paths` too.
