//! aura-ui-terminal's integration tests. They share one binary, since each test
//! binary links the crate and all of its dependencies again; add a test file
//! here as a module, not as a file of its own in `tests/`. `ui_memory.rs` is
//! the exception: it makes dhat the global allocator to weigh the heap, and
//! every test sharing its binary would add to the weight.

mod canvas_pick;
mod chat_load_perf;
mod integration_page;
mod pty_keys;
mod pty_terminal;
mod ui_load;
mod workflow_drag;
