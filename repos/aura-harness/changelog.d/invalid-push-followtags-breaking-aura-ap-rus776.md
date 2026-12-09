### Agent commands no longer break local git pushes

`run_command` stopped passing `push.followTags=use-git_ship` to the commands it starts. Git refused that invalid value in every push, local ones included, so aura-app's tests failed when an agent ran them. Network pushes from agent commands are still rewritten to a URL nothing serves. aura-app's tests now run git cut off from the machine's system, global and inherited git config.
