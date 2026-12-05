### GitHub repos named in the chat open on GitHub

##### Added

- A GitHub repo named in a chat message, such as `cypher-asi/aura-billing`
  in a code span or in prose, is now a link, in the terminal UI and the
  desktop app alike. A click opens `https://github.com/owner/repo`, unless
  the agent's workspace holds it as a path: a file of that path still
  opens as before, a folder says it is one, and a path in a folder named
  as its owner says there is no such file. `owner/repo#12` links to the
  issue or pull request, and `github.com/...` written without `https://`
  links to that page. Right-click copies the repo's GitHub address.
  Branch names (`aura/x`, `feature/y`) and word pairs (`and/or`) stay
  plain text.
