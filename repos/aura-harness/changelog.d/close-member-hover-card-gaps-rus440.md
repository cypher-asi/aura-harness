### A member's card and row agree, and its todos show after a restart

##### Fixed

- In a channel's MEMBERS, a member that reported its task finished keeps it on its row and its card alike, marked done: `✓ Footer` on the row, a green `✓` before the title on the card, with what was asked still under it. Its card no longer says `No task` while its row shows the old title. New work shows over it; work that stopped drops it, and both show the member's title. The last finished task is kept across restarts.
- A member with no task handed to it shows on its card the title or subtask its row shows (`aura_ui::member_card::shown_title`, `shown_label`), at any depth.
- After a restart, every channel member's todos show on its card straight away, read from its open session or its saved checkpoint (`Checkpoints::load_current_todos`, the startup step `MemberTodos`), instead of once its list changed or its chat was opened.
