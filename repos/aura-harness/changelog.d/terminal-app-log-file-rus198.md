### The terminal app writes a log

##### Added

- `aura` in terminal mode logs to `AURA_HOME/logs/aura.log`, at `info`
  unless `RUST_LOG` says otherwise. Before, terminal mode logged nothing
  at all, so a failed cloud turn or update left no trace to read
  afterwards. Nothing goes to the screen or stderr. The log rotates at
  10 MiB, keeping `aura.log.1` to `aura.log.3`, so it never grows past
  about 40 MiB.
