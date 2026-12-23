//! aura-app's integration tests. They share one binary, since each test binary
//! links the crate and all of its dependencies again; add a test file here as a
//! module, not as a file of its own in `tests/`.

mod agent_list_perf;
mod channel_terminal;
mod chat_load_perf;
mod cloud_live;
mod desktop_restart;
mod highlight_priority;
mod hub_door;
mod hub_serve;
mod shutdown_perf;
mod startup_perf;
mod uploads_api;
