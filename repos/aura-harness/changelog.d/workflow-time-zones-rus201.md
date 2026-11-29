### Workflow schedules take any time zone

##### Changed

- A workflow's schedule can be set in any named time zone, such as
  `Europe/Paris` or `America/New_York`, not only the system's or UTC,
  and keeps to that zone's wall clock when its clocks change. An
  unknown zone is refused with a message.
