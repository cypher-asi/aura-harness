### Model, effort and account slug only in the status line

##### Changed

- The strip at the top right is gone from the desktop's title bar and
  the terminal's header row (`● Opus 5.5 · high · CM`). The model, its
  thinking level and the account slug now show in one place only: the
  status line under the chat input, in the channel's chat and in a
  member's chat alike, for example `YOLO · Opus 5.5 · high · CM`.
- The account slug (`CM` is Claude Max; `CP` Claude Pro, `CG` ChatGPT,
  `OR` OpenRouter, `ZO` zOS, `LO` signed out) follows the thinking level
  in the same secondary gray as the model, and gives way before the
  thinking level when the line is short.
- What the strip's dot and database line said moves to the status line
  as alerts after the slug: `API offline` in red once the local API
  server reports it is down (never before its first report), and the
  database's offline line in the warning color. A healthy app shows
  neither.
