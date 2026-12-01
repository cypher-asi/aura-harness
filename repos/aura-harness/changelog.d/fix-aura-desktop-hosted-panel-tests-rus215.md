### A fold chevron in a side panel turns again

##### Fixed

- A click that folds or opens an agent in the agents list turns its
  chevron over the next frames again, instead of switching at once. The
  desktop now looks for the arrow in the row as the window shows it,
  since a hosted panel's grid cells are left blank and its view is what
  is painted. The desktop's tests read the panels' words the same way.
