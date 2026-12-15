### Fixed

- A cloud agent's TERMINAL tab, such as a channel member's on its cloud machine, behaves as one shell session, like a local terminal: `cd`, `export`, `unset` and `cd -` carry over to the next command, and the prompt follows the folder. The folder survives a restart of Aura; exported variables stay in memory and are never written to disk, and they travel to the machine only on the command's input, never in its command line. Moving an agent between this computer and the cloud opens its terminal in the new home.
- Commands typed in a cloud agent's terminal are kept in the chat's notes with the folder each ran in, as local ones are, so a chat reopened later still lists them.
- Commands in a cloud agent's terminal may run for 30 minutes, as local ones may, instead of 10.
