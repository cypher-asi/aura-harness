### Keep ZID and linked plans through temporary renewal failures

##### Fixed

- Aura keeps the signed-in profile when renewal is inconclusive and saves a rotated ZID session even if the original request is cancelled. Confirmed revocation still requires a new sign-in.
- Plan checks no longer carry over to another profile or a newly linked account. Temporary provider outages do not invalidate a plan.
- Cloud members keep their queued work when fleet access is denied. Aura distinguishes access denial from a request for a fresh ZID sign-in and waits for Retry.
