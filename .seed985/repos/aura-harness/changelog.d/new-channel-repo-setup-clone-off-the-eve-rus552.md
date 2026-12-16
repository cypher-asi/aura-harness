### A new channel's repo is set up without holding the app

##### Fixed

- Creating a channel with **Existing repo** or **New repo** no longer
  freezes the app while git clones, fetches or starts the repo (a clone
  could hold it for up to 10 minutes). The setup runs in the background
  and the app keeps responding; the channel is made and opened once its
  repo is ready. If the setup fails, no channel is made and the error
  still reads "Could not set up the channel's repo: …".

##### Added

- While a new channel's repo is being set up, CHANNELS shows a row for it
  with a spinner, its name and "setting up", where the channel will be
  listed. The new-channel form refuses that name until the setup ends,
  and a second channel can't be set up in the same folder at the same
  time.
