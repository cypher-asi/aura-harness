### Queue diagnosis reruns run only the named tests in every project

##### Fixed

- When the merge queue reruns failing tests on the target to tell a broken target from a broken entry, `.aura/queue-check.sh` now runs only those tests in every project (`cargo test ... -- --exact <names>`), the gateway, aura-db, zui, aura-api and the changelog fragment check included, not only in the harness. Before, an entry that changed a file at the repo's top reran every other project's whole suite there, and a flaky aura-api test failing in it hid that the changelog test had passed on main.
