### Transfer the merge queue to an enrolled cloud runner

##### Added

- A user-requested switch checks the waiting entries and manual pause before transferring the Git lease. The new runner cannot claim an unassigned lease, and reconnect never creates a machine.
