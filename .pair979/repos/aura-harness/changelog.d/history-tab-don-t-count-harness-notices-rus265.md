### A channel's HISTORY lists only what the user typed

##### Fixed

- A channel's HISTORY tab listed the harness's notices to the
  coordinator (merge queue changes, a failed merge, a finished
  background task, and turns that folded several of them with inbox
  replies) as messages the user typed to the coordinator: they were
  counted, shown raw under `to the coordinator`, and sent to a model for
  a one-line summary. HISTORY now leaves them out, on the terminal and
  the desktop alike, and asks no summary for them; only what the user
  typed is listed. The check that decides it
  (`aura_ui::events::is_typed_prompt`) reuses the chat's notice
  detection (`aura_ui::notice`). What the coordinator receives, the
  record and the chat are unchanged.
