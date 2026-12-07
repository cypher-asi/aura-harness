### The user and the coordinator hear of a spent plan at once

##### Fixed

- When a channel member stops on a plan or credit limit that only the
  user can lift, the channel now gets a post right away. The post names
  the account, the limit's window, the members held, when the limit
  resets, and the options: link another account, allow zOS credits, or
  wait. The coordinator gets a harness notice at the same time, so it
  stops sending work into the spent account. Before, these holds went
  only to a channel post gathered for 15 seconds, and the coordinator
  heard nothing. A member that owed no report was never reported, so
  the first word came only once later work hit the same limit.
- There is one alert per account and limit window. Members the same
  limit stops later join the open hold quietly. The hold clears at the
  reset, which drops the coordinator's notice if it is still queued.
  The next limit on that account is a new alert.
