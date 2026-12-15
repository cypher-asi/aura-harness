### Restarting Aura no longer starts a project snapshot build over

##### Fixed

- Closing Aura while cloud agents waited on their project's snapshot
  ended its build, and the next launch built it from scratch on a new
  builder machine, so each restart during a full build (one that can
  take well over 10 minutes) started every waiting agent's wait over.
  The next launch now resumes the build on the builder machine the
  closed app left behind, keeping what it had compiled, and falls back
  to a new builder when that fails. Builders made from an older base
  image are left alone.
