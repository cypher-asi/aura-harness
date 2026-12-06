### Batch 11 of the migration landed

##### Changed

- The design doc says how batch 11 landed: merged with main, once its
  own entry no longer merged; batch 8 landed on its own (q1272). It
  records that a buffer's cells are restyled through
  `cell_lines::ground` and that the `zui_only` scan counts a buffer's
  `set_style` as painting.
