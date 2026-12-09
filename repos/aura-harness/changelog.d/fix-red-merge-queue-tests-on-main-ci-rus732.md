### Merge queue tests pass on machines with no git identity

##### Fixed

- Two merge queue integration tests failed on CI, where git has no
  `user.name` or `user.email`: a test's `git merge` and `git commit-tree`
  ran without the test's own author, so git refused them. Every git
  command the tests run now carries its own identity, and the merge test
  checks that git really left a conflict to resolve.
