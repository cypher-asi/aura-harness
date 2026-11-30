### Machines placed while signed out stay manageable

##### Fixed

- Signing in to zOS locked every cloud machine this computer had placed
  while signed out. Waking, killing, replacing or sending work failed
  with "Placed by this machine's local profile; sign in as this machine's
  local profile to manage it", so older members could not be cleared
  without signing out. The user signed in here can manage those machines
  again. They keep the plan secrets they were given. Another zOS user's
  machines stay locked.
