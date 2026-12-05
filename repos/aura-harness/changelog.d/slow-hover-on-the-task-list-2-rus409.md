### TO-DO items light the moment the pointer reaches them

##### Fixed

- In the desktop app, hovering the TO-DO drawer's items lights them right away. Before, a move onto an item, off it or to the next asked for no new frame, so the highlight showed only when something else redrew the screen (a spinner, a timer, a streamed reply) and lagged behind the pointer. Moving onto a dock icon or a link of the merge entry modal could lag the same way and now lights at once too. A bench (`hover_timings`) and tests count the frames a hover asks for so the lag can't come back.
