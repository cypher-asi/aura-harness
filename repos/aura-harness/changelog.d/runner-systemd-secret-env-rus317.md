### The merge queue runner keeps its GitHub login when systemd starts it

##### Fixed

- A merge queue runner whose node was started by its systemd service
  (at boot, or by the app recycling it onto a new build) had no GitHub
  login: boxd gives a machine's secret placeholders only to the commands
  the app runs there, not to services, so the next time the app claimed
  the runner it removed git's and `gh`'s login, and the queue could
  neither land nor keep its lease. The service now reads the
  placeholders from a file only root can read, saved each time the app
  installs or starts it. Only boxd placeholders are kept there, never a
  real token. A node told to use a repository secret it doesn't have now
  says so in its log.
