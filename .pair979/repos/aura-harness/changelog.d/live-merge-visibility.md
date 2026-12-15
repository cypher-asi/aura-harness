### See what a merge is doing, live

##### Added

- The MERGE RUNNER row on a channel's MEMBERS tab names the merge under test, with its owner, PR, step and start time (`q830 · RUS271 #424 · test · since 19:23 · 2 queued`), and turns red when the run has said nothing for 10 minutes.
- A running merge's detail on the QUEUE tab says where it is tested, when its run last said anything and, for the cloud runner, when the runner last answered. A run silent for 3 minutes reads `quiet`; past 10 minutes, `no word for N min` in red.
- Clicking MERGE RUNNER opens its panel over the chat, as a member's row opens its chat: what runs now and waits, what happened lately, and each run's steps and whole output, streamed as it comes from this computer or the cloud runner, following the bottom until you scroll up.
- Each entry on the QUEUE tab starts its state line with its id (`q858 · queued 1 minute ago`), so `waits behind q830` points at a row you can find.
- A landed entry on the QUEUE tab reads `landed as 5c896bb4`, the commit it became on the target. Another finished entry without a PR reads `pushed c192cbfc`, the branch head it was pushed at. The detail's facts read `Pushed` and `Landed`, and a batch's line is shorter: `in batch of 3 · 2 min`.
- A coordinator's `queue_status` says where each entry was tested (`tested_on`). Under `testing.live` it gives, for each run under test, its step, percent done and minutes left, test count, newest feed lines, when it last said anything, how long it has been quiet, whether it reads as stuck, and when the cloud runner last answered.
- When a merge starts testing, the channel's coordinator gets a line in its chat right away, without starting a turn: `Merge queue: q830 started testing: #424 RUS271 aura/live-queue-tab-rus271 on aura-queue-8ca3 (waited 15 h 25 min)`.
- A channel's to-do drawer lists its merges as their own rows, owned by MQ: `Land #424 lexer (q830)` with how it stands (`test 812/2115 · 4m`, `#2 in line · ~14 min`, `landed 9f8e7d6`, or `failed: …` in red), each after the todo shipped with its branch. A member's chat lists the merges that member pushed. Merges that ended in the last day move under the finished to-dos. Clicking one opens the merge runner's panel at that run.
- A merge under test spins on the QUEUE tab, in IN FLIGHT and in the to-do drawer, as a working member does, instead of showing a half-filled dot.
- Clicking a merge on the QUEUE tab opens it over the chat, as a member opens its chat, with a close button. The QUEUE list stays beside it instead of being replaced by the detail and a back row. The panel shows every fact, the run as it happens, and the run's output as it comes, and its branch, PR, agent and action links work as on QUEUE.
- Each run's whole output is kept in `<work>/logs/<entry>-<attempt>.log` (the newest 30), and the runner's node serves it on `POST /v1/queue/log`.

##### Changed

- A todo handed to a member is done once the member reports it finished and pushed its code to the merge queue. Landing that code is the queue's work, and a landing records its merge commit on the todo. A real failure of the merge (not a cancel, not a merge replaced by a later push) reopens the todo for the coordinator to hand out again. Before this, the todo read as closed until the code landed.
