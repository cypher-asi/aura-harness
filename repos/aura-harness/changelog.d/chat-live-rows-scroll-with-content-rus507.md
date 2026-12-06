### Live chat rows scroll with the conversation

##### Fixed

- In the desktop app, the rows drawn live under a turn's last message no longer stay pinned to the bottom of the chat over the history when you scroll up. These are the `Thinking…` or `Running …` line, the thought's preview and its `show all thinking` row. They now sit right after the last message and scroll with it like any message, and they leave the screen when you scroll up far enough. Following the end, they stay in view as they grow.
- New tests cover both apps, scrolled up and following, with live thinking and with a running command (`aura-desktop` `native_tail_scroll`, `aura-ui-terminal` `live_tail_scroll`). The terminal UI already scrolled these rows with the history; its tests guard that.
