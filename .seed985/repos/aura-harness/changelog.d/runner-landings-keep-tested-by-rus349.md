### Merge queue: GitHub hiccups no longer fail entries, and runner landings name the runner

##### Fixed

- A landing push GitHub refused without a reason (`[remote rejected]
  (failed)`, q979 on 2026-12-04) failed the entry. It is now retried
  from the fetch, still fenced on the same lease, so a lease another
  queue took meanwhile still lands nothing.
- A target that couldn't be listed once after the checks passed
  ("could not read main on the remote", q980) failed the entry and threw
  its passed checks away. The landing push now goes on, and it is the
  check that counts: it never forces main, so a main that moved is
  retried.
- Entries the cloud runner tested and landed read as "tested on this
  computer" in `queue_status` and the QUEUE tab once they finished. They
  now name the runner's machine. A run started on this computer, or an
  entry queued again, is still this computer's.
