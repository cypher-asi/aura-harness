### Merge queue entries keep one id, from the runner, matching main

##### Fixed

- Only the cloud merge runner hands out entry ids now. A runner starting
  on a fresh disk counts on past every id named in main's history, so it
  never reuses one: q1 to q18 landed again between q781 and q874. The
  app's copy of the queue takes the runner's ids, and an agent that
  ships through the app hears the runner's number. Before, the app and
  the runner counted separately, and app q851 landed as runner q56, so a
  landing could reach main with no entry of the same id.

##### Added

- Every merge commit the queue makes ends with an
  `Aura-Queue-Entry: <id> <branch> <head>` trailer, so a landing names
  its entry even where no queue file does.
