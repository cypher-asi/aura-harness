### See what a merge is doing, live

##### Added

- The MERGE RUNNER row on a channel's MEMBERS tab names the merge under test, with its owner, PR, step and start time (`q830 · RUS271 #424 · test · since 19:23 · 2 queued`), and turns red when the run has said nothing for 10 minutes.
- A running merge's detail on the QUEUE tab says where it is tested, when its run last said anything and, for the cloud runner, when the runner last answered. A run silent for 3 minutes reads `quiet`; past 10 minutes, `no word for N min` in red.
- Clicking MERGE RUNNER opens its panel over the chat, as a member's row opens its chat: what runs now and waits, what happened lately, and each run's steps and whole output, streamed as it comes from this computer or the cloud runner, following the bottom until you scroll up.
- Each entry on the QUEUE tab starts its state line with its id (`q858 · queued 1 minute ago`), so `waits behind q830` points at a row you can find.
- A landed entry on the QUEUE tab reads `landed as 5c896bb4`, the commit it became on the target. Another finished entry without a PR reads `pushed c192cbfc`, the branch head it was pushed at. The detail's facts read `Pushed` and `Landed`, and a batch's line is shorter: `in batch of 3 · 2 min`.
- Each run's whole output is kept in `<work>/logs/<entry>-<attempt>.log` (the newest 30), and the runner's node serves it on `POST /v1/queue/log`.
