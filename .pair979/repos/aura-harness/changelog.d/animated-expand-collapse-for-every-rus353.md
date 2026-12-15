### Every collapsible opens and closes with the same motion

##### Changed

- Expanding and collapsing now moves smoothly everywhere in the desktop app, with the motion MEMBERS' ACTIVE already had (150 ms, easing out). This covers ARCHIVED and its days, INFO's sections, every other foldable heading or folding row in the side and left panels, and every button of the to-do drawer and the queued-messages panel: `—`/`+`, `+N more`, `less`, maximize/restore and `Show less`.
- The motion lives in one place. The shared heading and drawer components report each collapsible and how far it is open (`FoldControl`, `FoldExtent`), and the desktop starts the motion whenever a click changes that. A new collapsible built from these components animates with no work of its own.

##### Fixed

- Opening ARCHIVED (and anything else whose rows change height as headings come or go) no longer jumps a pixel or two as the click lands, and a list longer than its panel now opens and closes smoothly instead of switching at once. Rows move from where they were painted before the click.
