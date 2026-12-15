### The channel form's folder tests pass with a long or linked temporary folder

##### Fixed

- The channel EDIT form's folder tests failed where the temporary folder's path is long (the merge queue's `/var/tmp/aura-harness-tmp`) or reached through a link: the form cuts the folder to its field's width and shows it with links resolved, while the tests looked for the whole, unresolved path. They now resolve the folder and check exactly what fits in the field, so a path short enough to fit must still show whole.
- The REPO tab golden showed ages counted from 1970 (`2970w`), which went up by one every week and failed main. Its timeline is now hours and a day old (`2h`, `3h`, `1d`).
