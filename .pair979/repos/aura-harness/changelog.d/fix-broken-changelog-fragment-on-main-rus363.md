### The merge queue checks a changed changelog fragment

##### Fixed

- An entry that changes a harness changelog fragment or `CHANGELOG.md`
  now runs the changelog fragment check (`changelog_fragments` in the
  root package's tests), even when it changes no crate. Before, an
  entry of docs and a fragment checked nothing in the harness, so a
  fragment without its `### ` title landed and failed every entry
  tested after it. That fragment, `finish-runner-boot-proof-2-rus362.md`,
  now has its title.
