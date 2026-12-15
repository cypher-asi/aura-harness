### List rows centred again in the desktop window

##### Fixed

- Since lists got more room between items, a list row's text, icons,
  spinners and highlight could sit 2 px off its line's centre, and the
  highlight overhang or fall short. A row drawn for one list height
  (single-line lists, 1.5 rows) was reused at the other (each line of a
  two-line item, 1.25 rows), for example after switching between
  PROJECTS and BENCH or between the Kernel lists and a channel's
  MEMBERS. Each list height now keeps its own drawn rows, and one place
  sets where every line of a list row goes, for drawing and for the
  pointer alike.
