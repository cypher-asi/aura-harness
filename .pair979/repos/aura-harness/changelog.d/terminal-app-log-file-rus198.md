### The terminal app writes a log

##### Added

- `aura` in terminal mode logs to `AURA_HOME/logs/aura.log`, at `info`
  unless `RUST_LOG` says otherwise. Before, terminal mode logged nothing
  at all, so a failed cloud turn or update left no trace to read
  afterwards. Nothing goes to the screen or stderr. The log rotates at
  10 MiB, keeping `aura.log.1` to `aura.log.3`, so it never grows past
  about 40 MiB.
- `/where` (also `/logfile`) shows in the chat where that log is. It's
  listed in `/help`. `/log` still opens the agent's run log.
- Secrets never reach the log. Before a line is written, these become
  `[redacted]`:
  - API keys, and bearer or other tokens;
  - passwords, and values named `*_TOKEN`, `*_KEY`, `*_SECRET` or
    `DATABASE_URL`;
  - the password in a connection URL;
  - private keys and JSON web tokens.
