### Channel members are archived once their task is done

##### Changed

- A channel's coordinator now starts a new member for each new task, on a cloud machine of its own in a cloud channel. It gives more work to a member it has only to fix or tweak what that member did on its task, and that work carries the member's conversation on unless the coordinator asks for a fresh one. Before, it handed new tasks to any member that was free, and work on a new subject started over.
- A member is archived once a task the coordinator gave it, or that `/plan` started it on, is done: what it built is shipped, or its planning found nothing to plan. Its report reaches the coordinator first, and archiving it destroys its cloud machine as `/archive` does. A member whose work is unshipped, failed or waiting on an answer, or that has more work waiting, is kept, and so is one whose task you typed into its chat yourself.

##### Added

- MEMBERS lists a channel's archived members under ARCHIVE at its bottom, in the order they joined, the newest last; they are in the Archive tab too. A click or Enter on one shows its chat, and it stays archived. A member archived while its chat is on screen keeps it there.

##### Fixed

- The subagents of an archived member no longer show in MEMBERS as members of their own.
