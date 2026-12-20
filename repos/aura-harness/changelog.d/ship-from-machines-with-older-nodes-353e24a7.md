### Cloud machines launched before the ship fix can ship too

##### Fixed

- A managed cloud machine launched before "Cloud members on managed machines can ship" has a node without the route that hands a branch to the hub, and such a node can't be updated in place. The hub now reads the shipped commit from the machine's git object files instead, checks every object against its id, and publishes and queues the branch as for a new machine. Commits stuck on those machines by ships that failed as "commit ... is gone" come off when the member calls `git_ship` again. Only the rebuilt desktop app is needed; nothing changes on the machine.
