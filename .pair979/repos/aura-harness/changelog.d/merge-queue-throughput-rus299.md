### Merges land right away after the app restarts

##### Fixed

- After the app restarted while it was landing merges itself (its cloud
  runner stopped), the runner waited about 12 minutes before it landed
  anything: the landing lease the app's earlier run left still named the
  app, and nothing let go of it until it expired. On 2026-12-03 the
  queue sat idle from 20:55 to 21:10 UTC with 15 entries waiting. The
  restarted app now lets go of that lease at once, and the runner starts
  the next entry within one poll (15 seconds). Landing stays fenced on
  the lease, so an earlier run still alive can't land on it.
