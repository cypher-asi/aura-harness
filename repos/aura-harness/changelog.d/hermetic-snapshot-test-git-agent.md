### Cloud tests pass whatever the machine's git config

##### Fixed

- The snapshot and delta tests in `aura-engine-cloud` made their git repos with the machine's own git config, so they failed where it differed from the author's. `a_commit_only_origin_has_is_fetched` failed on the merge queue's runner because the runner's `init.defaultBranch` isn't `main`. Where git signs commits, 42 of the crate's 392 unit tests failed. Their git helper now ignores the system and global config, makes new repos on `main` with a fixed identity, and shows git's own error output when a command fails.
