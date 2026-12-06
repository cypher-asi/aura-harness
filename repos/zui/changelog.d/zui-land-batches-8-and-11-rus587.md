### Batches 8 and 11 of the migration landed together

##### Changed

- The design doc says how batch 8 landed: with batch 11, merged with
  main, once its own entry no longer merged. It records that a buffer's
  cells are restyled through `cell_lines::ground` and that the
  `zui_only` scan counts a buffer's `set_style` as painting.
