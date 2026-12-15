### Planned stops no longer use up a merge's attempts

##### Fixed

- Merges no longer fail as "interrupted 3 times while merging" just because the queue was stopped on purpose. When the queue's runner is stopped, restarted or handed back, when its node shuts down (including systemd stopping `aura-node.service`), or when the app quits, the merge under way goes back to its place without using one of its three attempts. If it was fetching, merging or pushing to main at that moment, that step gets up to 20 seconds to finish first, so a landing already under way is recorded as landed instead of being started over. Crashes, kills and stuck runs still count as before.
