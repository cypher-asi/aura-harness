### The merge queue's land step waits only for required GitHub checks

##### Changed

- Before landing, the queue reads which checks the target's branch
  protection and rulesets require and waits only for those (by check run
  name or status context, on the PR head or GitHub's test merge). When the
  target requires none, it lands its own tested merge without waiting for
  GitHub's CI, which never runs on the commit that lands. A required check
  not reported yet is waited for, and one pending past 20 minutes still
  fails the entry by name.
- If the protection or rulesets can't be read, the land step waits for
  every GitHub check as before, and its status says so (`waiting on
  GitHub check cargo test on PR #889 (every check: main's required checks
  could not be read)`).
- To make a check gate landing, mark it required on the target in GitHub
  (`docs/merge-queue-runner.md`, "Which GitHub checks gate landing").
