### Channels show how many of their agents are at work

##### Added

- Each row of CHANNELS ends in how many of the channel's agents are working right now, only while that is above 0, in the terminal and the desktop app. The count follows agents as they start and stop.
- Pointing at the count opens a card of those agents: each one's code and task title, its repo and branch, its folder (home shown as `~`) and whether it runs Local or Cloud. It closes when the pointer leaves the count or the window.
- The repo/branch and folder block is a reusable component (`aura_ui::workspace::WorkspaceBlock`, drawn by `aura_ui_widgets::components::workspace_block_lines`), so other places can show a repo, branch and folder the same way. Channel members now carry where they work (`AgentSummary::workspace`), read by the hub from git's own files for local agents and from the cloud hub for cloud ones.
- A branch icon (`Icon::Branch`, Carbon's `branch`).
