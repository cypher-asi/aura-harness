//! What the demo session says: a listing, a diff, test output and the
//! reply it streams. The snapshots and benchmarks show the same text.

pub(crate) const LISTING: &str =
    "aura-agent/\naura-app/\naura-cli/\naura-desktop/\naura-ui/\naura-ui-terminal/";

pub(crate) const DIFF: &str = "--- a/README.md\n+++ b/README.md\n@@ -1,3 +1,3 @@\n # AURA\n\
-A fast agent harness.\n+A fast and native agent harness.\n Runs locally.";

pub(crate) const TEST_OUTPUT: &str = "\x1b[32mrunning 42 tests\x1b[0m\n\
..........................................\n\
test result: \x1b[1;32mok\x1b[0m. 42 passed; 0 failed; 0 ignored";

pub(crate) const REPLY: &str = "Here's what I found for **{prompt}**:\n\n\
## Layout\n\n\
| Crate | Role |\n|---|---|\n\
| `aura-ui` | event protocol shared by the frontends |\n\
| `aura-ui-terminal` | the ratatui terminal UI |\n\
| `aura-desktop` | this window, drawn on the GPU with wgpu |\n\n\
The tests pass, and I updated the README:\n\n\
```rust\nlet session = aura_app::session::start(&options, mode).await?;\n```\n\n\
- Both UIs share one event loop\n- Fonts are Geist and Geist Mono\n\n\
See [wgpu](https://wgpu.rs) for the renderer.";
