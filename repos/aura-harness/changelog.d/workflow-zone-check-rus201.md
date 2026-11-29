### A workflow schedule in an unknown time zone is refused when saved

##### Fixed

- Saving a workflow whose schedule has a time zone or cron the scheduler
  can't read is now refused, with the reason shown in the canvas,
  instead of being stored and then skipped with only a log line. Such a
  workflow already stored shows the problem on its ignition node and
  can't be enabled until it's fixed.
