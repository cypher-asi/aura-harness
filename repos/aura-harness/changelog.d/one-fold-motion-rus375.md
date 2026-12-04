### One fold motion for every collapsible

##### Changed

- Every collapsible in the desktop app opens and closes with one shared motion, `aura_ui::design::FoldMotion` (150 ms, cubic ease-out, the same both ways). The chevron turn, the rows moving around a fold and the native chat's step groups all run on it.
- PROJECTS' project rows now fold with that motion; they used to snap open and shut. A benchmark in BENCH, and any two-line row that folds, now animates when it is clicked on its second line too.
- `crates/ui/aura-ui-terminal/COLLAPSIBLES.md` lists every collapsible, where it is drawn, how it starts the motion and whether it animated before; the style guide names the fold timing.
