### Pointing at a channel member shows what it is doing

##### Added

- In a channel's MEMBERS, pointing at a member's name opens a card of its work, in the terminal and the desktop app: its task's title and what it was asked, its todos each with its state (`Todos · 1 of 3 done`), and how many messages wait in its queue. A member with none of them says `No task`, `No todos` and `Nothing queued`. The card stands left of the panel on the member's row, stays on screen, and closes when the pointer leaves the name or the window, a dialog opens or the member leaves the list.
- Channel members now carry the task they work on (`AgentSummary::task`, `aura_ui::member_card::MemberTaskView`): the subject and text of the assignment they owe a report for, the text cut to 600 characters and kept across restarts. The card's model is `aura_ui::member_card::MemberCard`.
- The terminal's hover cards share one frame (`renderer/hover_card.rs`), the channel card of agents at work included.

##### Fixed

- The reader of a local member's repo and branch from git's files is in the repo: it sat in a `workspaces/` folder the `.gitignore` leaves out, so the channel card's branch could not build. It is `channels/workspace_git.rs` now.
