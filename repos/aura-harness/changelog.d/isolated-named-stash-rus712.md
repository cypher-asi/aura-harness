### Stash named files without unstaging other work

A named-file stash saves only the selected files’ staged and unstaged changes in a standard Git stash. Unrelated changes stay staged. To recover the named files without disturbing other paths, use the [two path-scoped `git restore` commands](../docs/local-git.md#stash-selected-files-on-request): restore the index from the stash’s second parent and the working tree from the stash itself.
