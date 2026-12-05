### INFO's copy buttons copy in the desktop app

##### Fixed

- In the desktop app, the copy buttons on a channel's INFO headings
  (`CHANNEL` copies the `#slug`, `PROJECT` the project's folder) put
  their text on the clipboard again and show the check for a moment,
  and the click no longer folds or opens the heading. Before, a click
  on one went to the heading behind it: the window paints the side
  panels itself and leaves the grid under them blank, and the check
  for buttons hidden under a menu read those blank cells as covered
  and forgot the buttons every frame. A click elsewhere on the heading
  still folds it, and a menu or notice over a button still takes the
  click.
