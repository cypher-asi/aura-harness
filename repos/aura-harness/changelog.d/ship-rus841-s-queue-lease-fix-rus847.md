### The runner's push check says why it refused, and holds the queue

##### Fixed

- A cloud runner that can't verify its push destination against the
  repository ID now says why: the push or fetch URL that isn't a plain
  github.com URL, the GitHub lookup that failed (`looking up o/r's
  repository ID: GitHub: ... Bad credentials (HTTP 401)`, with a note that
  a runner's token is its hub's repository secret, renewed through boxd),
  or the two IDs that differ. Before, every cause read `merge queue file:
  could not verify runner push destination against its repository ID`, as
  in the `lease_unknown` of 2026-12-11, which an expired runner token
  caused.
- That refusal is now the error the queue holds on (`UnverifiedDestination`):
  an entry whose landing push meets it is held and tried again, instead of
  failed as if it were the entry's fault.
