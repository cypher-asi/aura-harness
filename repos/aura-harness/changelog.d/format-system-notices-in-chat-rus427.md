### Chat notices read as clean labelled lines, each shown once

##### Changed

- The harness's notices in the chat (merge queue, local git, sign-in and the rest) no longer start with a literal `* `. A known kind leads with its label (`Merge queue`, `Local git`, `Sign-in`) in a lighter gray, and its key facts (queue ids, PR numbers, agent codes, branches, paths, commit hashes) are set in the terminal face, in the terminal UI and the desktop alike.
- A notice of several lines, such as the sign-in notice or `Members held until you act:`, is one notice: its later lines hang under the first line's words and `- ` items read as `•`.
- A long web address in a notice, such as the claude.ai sign-in URL that filled five rows, shows as its host and path cut short (`claude.ai/oauth/authorize…`). A click opens the whole address, and a right click copies it whole (on the desktop through the chat menu's Copy).
- Local git notes write their counts out: `2 commits from origin`, `1 commit`, `3 member branches` instead of `commit(s)` and `branch(es)`.

##### Fixed

- A notice that started or waited for a coordinator's turn, such as `Merge queue: q1074 landed: …`, showed twice in a row: once as its line and once as the turn's prompt. Its line is now posted only when the notice goes into a turn already running, and chats saved before show each such notice once.
