### Fixed

- A chat's TERMINAL tab is the user's own shell now, opened in the chat's folder: a channel's terminal starts in the channel's project folder (or its channel folder), and its prompt names that folder instead of the one `aura` was started from. `cd` works and carries over to the next command, and a channel whose project changes moves its open terminal to the new folder. Typed commands no longer go through the agents' `run_command` allowlist, which refused `cd`; agents' own commands keep their sandbox and allowlist unchanged.
