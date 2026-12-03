### A project snapshot is built once, and every waiting agent waits for it

##### Fixed

- Cloud agents waiting on their project's snapshot shared one build,
  but it ran inside whichever agent's start began it. Each start gave up
  after 20 minutes, the snapshot build included, so a full build that
  took longer was killed with that start, and the retry started another.
  The build now runs on its own until it ends, whatever happens to the
  start that began it, and the 20-minute limit no longer counts time
  spent on the snapshot.
- A builder machine boxd answered as "not found" a few seconds after
  making it failed the build, and that was taken for the project failing
  to build, so every other waiting agent was refused at that commit. It
  is now waited for, and only a build step that fails for the project's
  code refuses its commit.
