### Runner relay accepts where a push shipped from

##### Changed

- The runner relay's copy of an enqueue's origin accepts `shipped_from` (`local` or `cloud`), which the app's merge queue now records with each ship, and still refuses any other field or value.
