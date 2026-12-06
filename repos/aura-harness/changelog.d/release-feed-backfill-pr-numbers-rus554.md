### Release feed: backfilled landings carry their PR number

##### Fixed

- Changes the merge queue landed before the release feed existed now show their PR number in the feed: the backfill reads it from the queue's own history, since the merge commit on `main` names only the queue entry. Records backfilled without it get it on the next run, and running the backfill again otherwise changes nothing.
