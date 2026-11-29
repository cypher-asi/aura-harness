### Scheduled workflows fire

##### Added

- A workflow whose ignition is a schedule (a five-field cron, in the
  system's time or UTC) fires while the app runs, once it is enabled.
  Nothing fires while the app is closed. When it opens again, the fires
  missed meanwhile run once if the latest is under an hour old (the
  window is set per workflow, or misses can be skipped), and the rest
  are kept as one "missed" entry in its history. A fire is skipped,
  and kept as missed, while the workflow's last run is still going.
  Disabling a workflow forgets its next fire.
