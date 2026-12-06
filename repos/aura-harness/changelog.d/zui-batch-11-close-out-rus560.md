### zui close-out: one scrollbar, regions instead of cell marks

##### Changed

- The panels', popup cards' and dialogs' scrollbars are one zui
  component; they look as before.
- The desktop reads centred icons and held shimmers from the frame's
  regions instead of tagged cells; `ICON_MARK` and `SHIMMER_MARK` are no
  longer public.
- The app's own fold and flash motion gave way to zui's.
- The cell goldens keep one witnessed screen a test module.
- `docs/design-system.md` describes the UI as drawn through zui.
