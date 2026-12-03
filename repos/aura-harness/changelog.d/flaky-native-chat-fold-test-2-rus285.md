### A group of steps folds over the turn even as an image thumbnail lands

##### Fixed

- In the native chat, a group of steps clicked on the frame an image's
  thumbnail finished decoding now folds open or shut over the turn.
  Before, the thumbnail's repaint dropped the group's rows from before
  the click, so it snapped to its new height with no animation. This
  also made the desktop test
  `a_group_of_steps_folds_open_and_shut_over_the_turn` fail now and then
  under load.
