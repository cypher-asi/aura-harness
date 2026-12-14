### Pin disposable queue reads to one start

##### Added

- Serialize local runner restart and drain with page reads and reject stale registrations even when runner labels repeat. Live runner routes are unchanged.
