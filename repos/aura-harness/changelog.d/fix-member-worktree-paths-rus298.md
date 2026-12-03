### Channel members work in their own worktree again

##### Fixed

- A channel member's worktree is now made where the app looks for it. With the default relative data directory (`./aura_data`) and the app running below the repository's top, git made the worktree under the top while the app used a folder without a `.git` under its own directory, so the member's tools and `git_ship` ran in the user's shared checkout. The data directory and every worktree path are now absolute before git runs or a folder is stored.
- Members from older builds are repaired: their relative folders are anchored to the launch directory as the app opens, and opening or restoring such a member moves its worktree from where git made it to its own folder with `git worktree move`, keeping committed and uncommitted work. A member branch checked out in the user's own checkout is left alone with an error.
