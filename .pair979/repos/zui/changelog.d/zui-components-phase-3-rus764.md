### Every zui component follows one folder layout

##### Changed

- Each kit component's `style.rs` names its classes and variants as
  constants (`zui::kit::button::CLASS`, `LABEL`, `PRIMARY`...), which its
  view, rules and tests use; no class is a string literal anywhere else.
- Every component has a `view.rs`: a specialisation's decoration
  (icon button, copy button, tooltip) lives there too.
- Props with a key implement `Keyed`, and composites forward events to
  their child components with `Cx::forward`.
- Panel, Collapsible and Popup take their children through slots:
  `Panel::view(..).fill_slot([body])` replaces the `body` and `content`
  props. Tooltip fills its popup's slot with its words.
- Modal is split by concern: its field types are in `modal/field.rs` and
  its key and pointer handling in `modal/update.rs`; every public path is
  unchanged.
