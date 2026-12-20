### The merge queue no longer runs `gh auth token` before every git command

##### Fixed

- The app no longer runs `gh auth token` before every git command of the merge queue (about every 2 seconds with a few repos open). The token `gh` printed is kept in memory for 5 minutes per repo. `gh` is asked again within 30 seconds when it had no token or GitHub refused the kept one, so a new `gh auth login` is picked up without a restart.
