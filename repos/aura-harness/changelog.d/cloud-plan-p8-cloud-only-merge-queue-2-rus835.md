### The merge queue never moves to this computer on its own

##### Changed

- A repo with a cloud merge queue runner no longer lands on this computer
  when the runner gets into trouble (`docs/aura-in-the-cloud.md` P8). The
  app recycles a stuck runner twice, as before. After that it replaces
  the runner's machine with a fresh one under the same name, at most once
  an hour, where it used to hand the queue back to the laptop for an
  hour. Merges wait for the runner meanwhile, and the HOST row and QUEUE
  tab say so. The machine is replaced only once the lease on GitHub shows
  the runner stopped, never because it stopped answering, which a laptop
  offline also sees.
- While the runner owns the queue the app runs no merge processor for
  that repo. Its queue only shows the runner's. `/local`, the runner's
  Stop and `/cloud stop-runner` still land merges here, behind the lease,
  and start the processor then.
- Repos without GitHub or a boxd key keep landing on this computer
  exactly as before.

##### Removed

- The automatic hand-back to this computer, the hour before the runner
  was tried again, and the merge queue library's fallback after three
  missed polls (`FALLBACK_MISSES`).
