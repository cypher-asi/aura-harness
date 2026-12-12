//! The chat as last drawn: its rendered lines, where its rows, images and
//! buttons were, and what the next frame reuses.

use super::{smooth, CellRun, CodeCopyHit, ImageHit, ProseMeasure, ProseRow, ToggleRow};
use crate::renderer::ChatLineCache;
use ratatui::layout::Rect;
use std::collections::{HashMap, VecDeque};

/// The chat as last drawn, and the caches the next frame reuses.
#[derive(Debug)]
pub(crate) struct ChatView {
    /// Rendered lines of each message, reused between frames
    pub(crate) chat_lines: ChatLineCache,
    /// Rendered lines of each shell command, for the terminal pane
    pub(crate) terminal_lines: ChatLineCache,
    /// Total chat lines in the last frame
    pub(crate) line_count: usize,
    /// Chat rows of the last frame that expand or collapse a group of
    /// steps or one step when clicked
    pub(crate) toggle_rows: Vec<ToggleRow>,
    /// First chat line shown in the last frame
    pub(crate) first_line: usize,
    /// Width of the chat text area in the last frame (0 before the first)
    pub(crate) width: u16,
    /// Whether new activity blocks start expanded (`Ctrl+O` toggles)
    pub(crate) activity_expanded: bool,
    /// Groups of steps the user opened (`true`) or closed, by the id of
    /// their first message
    pub(crate) group_open: HashMap<u64, bool>,
    /// The `records for this turn` rows under thinking steps the user
    /// opened (`true`) or closed, by the step's message id; the rest
    /// follow [`Self::activity_expanded`]
    pub(crate) records_open: HashMap<u64, bool>,
    /// Plan cards the user opened (`true`) or folded, by the id of their
    /// `create_plan` message; the rest are open only while newest
    pub(crate) plan_open: HashMap<u64, bool>,
    /// Current streaming message (being built)
    pub(crate) streaming_content: String,
    /// The chat's prose rows from the last frame
    pub(crate) prose_rows: Vec<ProseRow>,
    /// Panel item lines set in the content face, centred icon glyphs and
    /// held shimmers, from the last frame
    pub(crate) content_runs: Vec<CellRun>,
    /// How wide prose is in the front end's proportional face, if it has one
    pub(crate) prose_measure: Option<ProseMeasure>,
    /// The chat as last drawn, for a front end that scrolls it by pixels
    pub(crate) smooth: smooth::SmoothScroll,
    /// Image thumbnails in the chat in the last frame
    pub(crate) image_hits: Vec<ImageHit>,
    /// Copy buttons of code blocks in the chat in the last frame
    pub(crate) code_copy_hits: Vec<CodeCopyHit>,
    /// Links in the chat's text on screen in the last frame
    pub(crate) link_hits: Vec<super::chat_links::ShownLink>,
    /// The avatars beside the headers on screen in the last frame that
    /// open their sender's chat, as the name beside each does
    pub(crate) avatar_links: Vec<super::chat_links::ShownAvatar>,
    /// The agent codes the chat's text makes links of
    pub(crate) agent_codes: std::sync::Arc<super::agent_links::AgentCodes>,
    /// Links a click opened while [`Self::hold_links`], which tests read
    /// instead of starting a browser
    pub(crate) opened_links: Vec<String>,
    /// Keep links in [`Self::opened_links`] instead of handing them to the
    /// system's opener: always in this crate's tests, and in a front
    /// end's tests that ask for it ([`super::App::hold_opened_links`])
    pub(crate) hold_links: bool,
    /// Thumbnails of the images waiting in the input, in the last frame
    pub(crate) pending_image_areas: Vec<(Rect, usize)>,
    /// The ATTACHED strip's box, borders included, in the last frame
    pub(crate) attached_strip: Option<Rect>,
    /// The cells of the input's `[image N]` tokens and their labels, in
    /// the last frame the terminal drew the input's text itself
    pub(crate) input_token_areas: Vec<(Rect, usize)>,
    /// The remove buttons of the attachments waiting in the input, in the
    /// last frame
    pub(crate) pending_remove_areas: Vec<(Rect, crate::events::AttachmentKind, usize)>,
    /// Images of messages sent to a busy agent, by message text, until
    /// the chat shows the message
    pub(crate) queued_images: VecDeque<super::images::QueuedAttachments>,
    /// Policy decisions of calls the turn in flight has not shown yet,
    /// until it shows them or ends
    pub(crate) early_policies: Vec<EarlyPolicy>,
    /// A jump to one of the chat's blocks, and the block it lit
    pub(crate) jump: super::chat_jump::ChatJump,
    /// When a sender and time header on screen in the last frame next
    /// reads differently, so the chat is drawn again then
    pub(crate) time_due: Option<std::time::Instant>,
}

/// A tool call's policy decision that came before the call: a cloud turn's
/// copied record can overtake its stream.
#[derive(Debug)]
pub(crate) struct EarlyPolicy {
    /// Tool use id of the call
    pub(crate) id: String,
    pub(crate) tool: String,
    pub(crate) decision: String,
}

impl Default for ChatView {
    /// Nothing drawn yet; the terminal pane's cache renders shell commands.
    fn default() -> Self {
        Self {
            chat_lines: ChatLineCache::default(),
            terminal_lines: ChatLineCache::terminal(),
            line_count: 0,
            toggle_rows: Vec::new(),
            first_line: 0,
            width: 0,
            activity_expanded: false,
            group_open: HashMap::new(),
            records_open: HashMap::new(),
            plan_open: HashMap::new(),
            streaming_content: String::new(),
            prose_rows: Vec::new(),
            content_runs: Vec::new(),
            prose_measure: None,
            smooth: smooth::SmoothScroll::default(),
            image_hits: Vec::new(),
            code_copy_hits: Vec::new(),
            link_hits: Vec::new(),
            avatar_links: Vec::new(),
            agent_codes: std::sync::Arc::default(),
            opened_links: Vec::new(),
            hold_links: cfg!(test),
            pending_image_areas: Vec::new(),
            attached_strip: None,
            input_token_areas: Vec::new(),
            pending_remove_areas: Vec::new(),
            queued_images: VecDeque::new(),
            early_policies: Vec::new(),
            jump: super::chat_jump::ChatJump::default(),
            time_due: None,
        }
    }
}
