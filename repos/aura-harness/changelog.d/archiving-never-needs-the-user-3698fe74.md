### Archiving never needs the user

Archiving a member, and the cloud machine it runs on, now always goes ahead on the first ask, whoever asks.

- **You archive.** Archive in an agent's menu no longer waits for `y`. `/archive` and the Archive button are no longer refused when the member's work can't be saved, so there is no second `/archive` within 10 minutes.
- **A coordinator archives.** `manage_members` `archive` is never refused for unsaved or unreadable work and has no `accept_loss`; the coordinator is told archiving is its own call. A cloud member whose machine can't be checkpointed or read, as every managed slot is today, is archived without a question to you.
- **Work is still saved first.** Each member is checkpointed before it is archived, and a cloud member's work is still copied home before its machine goes.
- **Nothing is lost silently.** When a checkpoint fails, can't read the workspace or leaves untracked files out, the archive says so afterwards: `manage_members` answers `archived; not saved: …`, and the member's chat and a post under its name in the channel say "Archived with work not saved: …" with the commits and files, and where they still are. A local member's work stays in its worktree and branch.
- **A machine that can't be copied home ends with the archive.** It used to stay, with a note asking you to run `/local force`. It now ends by the path `/cloud destroy` takes: set aside, hibernated, for the recovery window when no confirmed checkpoint covers its work and the provider can keep it, destroyed otherwise (a managed slot is released). The member's chat, the channel and the coordinator are told which machine, what it held and whether it is kept or gone.

Unchanged: Stop still asks for `y`, as archiving a channel does; `/local`, `/cloud`, Destroy machine and Replace machine keep their second ask; `cloud_replace` keeps `accept_loss` with your yes; and a member that reports its own task done with work not on the remote is still kept rather than archived by the app.
