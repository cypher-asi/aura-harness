### A whole-app test for the channel terminal's folder

##### Added

- An integration test (`aura-app`, `tests/it/channel_terminal.rs`) starts a real session on temp folders and drives a channel's TERMINAL tab through the UI's events: `pwd` prints the channel's project folder, a `cd` carries over to the next line, changing the channel's project moves the terminal to the new folder with the old `cd` dropped, and a channel without a project opens in `<data_dir>/channels/<slug>`.
