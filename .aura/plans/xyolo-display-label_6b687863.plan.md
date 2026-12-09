---
name: xYOLO display label
overview: Show the xyolo approval level as "xYOLO" wherever the UI displays it, keeping identifiers and serialized names unchanged.
created_at: 2026-12-09T06:44:34Z
author: a026380e2c06e75634c985d6d38544901fc88470bc7aed3ec08947e3ac34bb67
model: claude/claude-opus-5-5
machine: aura-rus770-a026
todos:
- id: label
  content: Change approval_label and XYOLO_WARNING display text
  status: pending
- id: tests
  content: Update tests and golden, add footer label test
  status: pending
- id: ship
  content: Run tests/clippy, changelog, git_ship
  status: pending
---

# xYOLO display label

Show the xyolo approval level as "xYOLO" wherever the UI displays it, keeping identifiers and serialized names unchanged.

## Todos

- [ ] Change approval_label and XYOLO_WARNING display text
- [ ] Update tests and golden, add footer label test
- [ ] Run tests/clippy, changelog, git_ship

<!-- end of generated header: edit below -->

## Where the name is displayed

- `aura-ui-terminal/src/app/dropdown.rs` `approval_label` feeds both the footer button (bottom-left) and the dropdown rows. Change `"XYOLO"` to `"xYOLO"` there.
- `aura-app/src/event_loop/modes.rs` `XYOLO_WARNING` is the status warning shown on switching to that level; it starts with `XYOLO:`. Change it to `xYOLO:`.
- `ApprovalLevel::name()` (`xyolo`), serde values, `/approval xyolo`, CLI flags and env values stay as they are. The `Approval: xyolo — ...` notice uses the typed name like every other level, so it stays.

## Tests

- Update the dropdown unit tests, the footer button render test, the golden file and the warning test to expect `xYOLO`.
- Add a render test that picks xyolo and asserts the footer button reads `xYOLO`.
- Changelog entry in `repos/aura-harness/changelog.d/`.
