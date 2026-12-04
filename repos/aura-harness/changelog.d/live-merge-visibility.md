### See what a merge is doing, live

##### Added

- The MERGE RUNNER row on a channel's MEMBERS tab names the merge under test, with its owner, PR, step and start time (`q830 · RUS271 #424 · test · since 19:23 · 2 queued`), and turns red when the run has said nothing for 10 minutes.
- A running merge's detail on the QUEUE tab says where it is tested, when its run last said anything and, for the cloud runner, when the runner last answered. A run silent for 3 minutes reads `quiet`; past 10 minutes, `no word for N min` in red.
- Clicking MERGE RUNNER opens its panel over the chat, as a member's row opens its chat: what runs now and waits, what happened lately, and each run's steps and whole output, streamed as it comes from this computer or the cloud runner, following the bottom until you scroll up.
- Each run's whole output is kept in `<work>/logs/<entry>-<attempt>.log` (the newest 30), and the runner's node serves it on `POST /v1/queue/log`.
