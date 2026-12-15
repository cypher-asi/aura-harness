### The Integrations tab opens at once and fills in as each check comes back

##### Fixed

- Opening INTEGRATIONS showed "Loading…" for about half a second, and up to
  half a minute on a slow network or a stuck `gh`: every integration was
  checked one after another, twice, and the GitHub account lookup for
  commit credit ran before the list was sent. The list now shows in under
  a millisecond from what is known, each integration is checked in
  parallel under its time limit and fills in its row as it comes back (a
  quiet muted dot until then), and a slow, failing or panicking one holds
  up none of the others. The last checks are kept between openings, so a
  second opening shows the known states straight away.
