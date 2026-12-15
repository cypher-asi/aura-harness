### Fixed

- A chat's TERMINAL tab behaves as one shell session. Besides `cd`, what a command exports carries over to the next one: `export FOO=1`, `unset FOO` and `cd -` all work across commands. A command that ends its shell (`exit`), is stopped or times out leaves the terminal as it was. Unexported variables, aliases, functions and shell options still last for one command only.
- Each command in the terminal keeps the prompt it was typed at: after `cd code` the line still reads `[you@host ~]$ cd code` and the prompt under it reads `[you@host code]$`, instead of every earlier line being redrawn with the new folder. A chat reopened later shows its commands after the folders they ran in.
- A terminal's folder survives a restart of Aura: each chat's terminal opens where it was left, unless the chat's folder moved or that folder is gone. Exported variables are not kept across a restart and are never written to disk.
- The channels list no longer goes back to an older state when two refreshes overlap: a list that took longer to fill in than a later one is dropped, so a channel moved to another project is not shown under the one it left.
