//! # aura-ui-terminal
//!
//! Layer: ui
//!
//! Cyber-retro terminal UI library for AURA CLI.
//!
//! This crate provides a standalone terminal UI that can be embedded in any
//! Rust application wanting the AURA terminal experience.
//!
//! ## Features
//!
//! - **Cyber Aesthetic**: Neon colors, ASCII art, box-drawing UI
//! - **Rich Components**: Messages, tool cards, diffs, modals
//! - **Themes**: Night (cyber, the default) and Day, chosen with `/theme`
//!   and kept between runs; Matrix, Synthwave and Minimal by name
//! - **Animations**: Spinners, progress bars, streaming text
//! - **Responsive Layout**: Adapts from 40-char to 200-char terminals
//! - **Input System**: History, autocomplete, slash commands
//!
//! ## Quick Start
//!
//! ```rust,no_run
//! use aura_ui_terminal::{Terminal, App, Theme, TerminalError};
//!
//! fn main() -> Result<(), TerminalError> {
//!     let theme = Theme::cyber();
//!     let mut terminal = Terminal::new(theme)?;
//!     let mut app = App::new();
//!
//!     terminal.run(&mut app)?;
//!     Ok(())
//! }
//! ```

#![forbid(unsafe_code)]

pub mod alerts;
pub mod canvas;
pub use aura_ui::events;
pub use aura_ui::host;
pub use aura_ui::icon;
pub use aura_ui::inbox;
pub use aura_ui_widgets::{animation, ansi, components, design, themes, zui_look};
pub mod input;
pub use aura_ui::repo;
pub mod layout;
pub use aura_ui::mode_command;
pub mod pace;
pub use aura_ui::member_card;
pub use aura_ui::sandbox;
pub use aura_ui::workspace;
pub use aura_ui::workspace_group;
pub mod view;

mod app;
mod input_wrap;
mod renderer;
mod terminal;

#[cfg(test)]
mod golden_tests;
#[cfg(test)]
mod wall_clock;

/// Reading the clipboard and the primary selection, for a front end that
/// reads them its own way and hands the result to [`App::paste_clipboard`].
pub use aura_ui_widgets::clipboard;
use aura_ui_widgets::graphics;

// Re-exports for convenience
pub use alerts::AlertSettings;
/// The agent a chat link opens, for a front end that finds the link under
/// a right click itself and opens that agent's menu
/// ([`App::open_agent_menu`]).
pub use app::agent_links::agent_link_id;
/// What copying a file link puts on the clipboard, for a front end that
/// copies links itself.
pub use app::file_links::link_copy_text;
/// The GRAPH tab's cards and wires, for a front end that draws them.
pub use app::flow::{
    layout as flow_layout, FlowState, MAX_ZOOM as FLOW_MAX_ZOOM, MIN_ZOOM as FLOW_MIN_ZOOM,
};
/// The context ring's character for a share, and the share a character
/// stands for, for a front end that draws rings itself
/// ([`App::set_host_rings`]).
pub use app::hud::context_usage::{context_ring_percent, ring_symbol};
pub use app::AgentsTab;
pub use app::App;
pub use app::AppState;
pub use app::ArchiveRow;
pub use app::BarEnd;
pub use app::CellRun;
pub use app::ChannelGroup;
pub use app::ChatScroll;
pub use app::ChatTab;
pub use app::ClickCounter;
pub use app::ContextIndicator;
pub use app::DockCell;
pub use app::FoldControl;
pub use app::FoldExtent;
pub use app::FoldKey;
pub use app::FoldRow;
pub use app::HostedCanvas;
pub use app::HostedWorkflow;
pub use app::InboxRow;
pub use app::InputDragPoint;
pub use app::InputSlot;
pub use app::LastSelection;
pub use app::ListBand;
pub use app::ListPitch;
pub use app::MemberRow;
pub use app::NodeField;
pub use app::NoticeLift;
pub use app::OpenWorkflow;
pub use app::Overlay;
pub use app::Pane;
pub use app::PaneChrome;
pub use app::PaneSplits;
pub use app::PaneTab;
pub use app::PanelLink;
pub use app::PowerExit;
pub use app::ProjectPick;
pub use app::ProseMeasure;
pub use app::ProseRow;
pub use app::RecordsTab;
pub use app::RunKind;
pub use app::Selection;
pub use app::SettingsArea;
pub use app::ShellApp;
pub use app::SidePanelTab;
pub use app::SideScope;
pub use app::SwarmView;
pub use app::TextSlide;
pub use app::TitleStyle;
pub use app::WebhookSecret;
pub use app::WorkflowGraph;
pub use app::WorkflowPanel;
pub use app::WorkflowTab;
pub use app::WorkspaceMove;
pub use app::WorkspaceTarget;
pub use app::DOUBLE_CLICK;
pub use app::SELECTION_FILE;
#[doc(hidden)]
pub use app::{encode_key, encode_mouse, MouseReport, MouseReportKind};
#[doc(hidden)]
pub use app::{FrameNotes, LayoutNotes};
/// What the user chose about how the app looks, and the file it is kept
/// in between runs: day or night, and the panels' borders.
pub use aura_ui::{
    Appearance, AppearanceFile, BorderPanel, PanelBorders, TabStyle, ThemeMode, APPEARANCE_FILE,
};
/// What the clipboard was seen to hold, for a test that answers the text
/// menu's question ([`App::set_clipboard_peek`]).
#[doc(hidden)]
pub use aura_ui_widgets::clipboard::Peek as ClipboardPeek;
pub use events::{UiCommand, UiEvent};
pub use icon::Icon;
pub use mode_command::{ApprovalLevel, ModeCommandError, PermissionMode, SlashModeCommand};
/// How fast the loading animation goes, for a front end with a frame
/// loop of its own ([`App::set_animation_pace`]).
pub use pace::{AnimationPace, Load};
/// Draws the whole UI into a ratatui frame; frontends other than
/// [`Terminal`] (the desktop app) call it with their own backend.
pub use renderer::render;
/// Rows under the panels' bottom borders, for a front end that places
/// the grid in a window of its own.
pub use renderer::{MIN_CHAT_ROWS, ROWS_UNDER_PANELS};
#[doc(hidden)]
pub use terminal::frames;
pub use terminal::Terminal;
pub use themes::Theme;

#[derive(Debug, thiserror::Error)]
pub enum TerminalError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("render error: {0}")]
    Render(String),
    #[error("{0}")]
    Internal(String),
}

// Component re-exports
pub use components::{
    Activity, DiffLine, DiffView, HeaderBar, Message, MessageRole, ProgressBar, StatusBar,
    ThinkingStep, ToolStatus, ToolStep,
};

/// Library version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
