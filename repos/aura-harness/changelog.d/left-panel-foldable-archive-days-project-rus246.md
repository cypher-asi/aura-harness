### Foldable ARCHIVE days and a failed agent's dot on PROJECTS

##### Changed

- The agents panel's ARCHIVE heads each day with the foldable one-row
  day heading a channel's archived members use (`day_heading`, rows
  from `app::days`). A click folds the day to its heading or opens it,
  the pointer lights it, and folded days are kept while another app is
  in front. The desktop paints the same view and takes the same clicks.
- A failed agent's icon on PROJECTS is the red agent dot
  (`StatusDot::Failed`) the channel panel's rows use, in place of `!`.
  The spinner of a busy agent still comes first.
