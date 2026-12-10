### Clicking a member's task title opens the agent

##### Fixed

- In a channel's MEMBERS, each row shows the member's task title. Clicking that title now opens the agent, just as clicking the rest of the row does, in the terminal and on the desktop. It used to open the member's card as a dialog. The title is no longer underlined as a link.
- The card dialog still opens: click the member's code at the right end of its row. Hovering the code still shows the card.
- `aura-app` builds again: a merge had left two copies of the event loop's `sweep`, and two files had gone one line over the size limit.
