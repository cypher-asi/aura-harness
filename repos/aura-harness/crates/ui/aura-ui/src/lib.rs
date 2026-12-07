//! # aura-ui
//!
//! Layer: ui
//!
//! What every AURA frontend shares, independent of how it draws: the
//! [`UiEvent`] / [`UiCommand`] protocol between a UI and the agent event
//! loop, input history, tool-call formatting, the sandbox file tree, the
//! `/mode` parser and the icons ([`icon::Icon`]). The ratatui terminal
//! (`aura-ui-terminal`) and the native desktop app (`aura-desktop`) both
//! build on it.

#![forbid(unsafe_code)]

pub mod account_slug;
pub mod ansi;
pub mod appearance;
pub mod avatar;
pub mod benchmarks;
pub mod channel_mention;
pub mod design;
pub mod events;
pub mod flow;
pub mod format;
pub mod history;
pub mod host;
pub mod icon;
pub mod inbox;
pub mod member_card;
pub mod mode_command;
pub mod notice;
pub mod popup;
pub mod provenance;
pub mod reply;
pub mod repo;
pub mod run_log;
pub mod sandbox;
pub mod selection;
pub mod workspace;
pub mod workspace_group;
pub mod zui_look;

pub use appearance::{
    Appearance, AppearanceFile, BorderPanel, PanelBorders, TabStyle, ThemeMode, APPEARANCE_FILE,
};
pub use events::{UiCommand, UiEvent};
pub use history::InputHistory;
pub use mode_command::{ApprovalLevel, ModeCommandError, PermissionMode, SlashModeCommand};

pub mod plan_input;
