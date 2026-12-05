//! The icons every AURA front end draws, from IBM's Carbon set
//! (`@carbon/icons`, Apache-2.0; the license and what we took are in
//! `assets/carbon/`).
//!
//! UI code names an [`Icon`] rather than a character. A front end that
//! can draw vectors (the desktop app) writes its [`Icon::hosted`]
//! character, a private-use codepoint, into a cell and fills the icon's
//! [`Icon::segments`] there, two cells wide. A terminal, which only has
//! the user's font, writes [`Icon::fallback`]: the plain Unicode glyph
//! the UI drew before the icons came. Both take the same columns, so a
//! layout is the same either way. A terminal whose font draws Carbon's
//! icons at these codepoints can opt in to [`Icon::hosted`] too (the
//! appearance's `icon_font`).
//!
//! A new icon is appended to [`Icon::ALL`], so no codepoint already
//! handed out moves: a font mapping them keeps working.

mod arc;
mod carbon;
mod path;

pub use path::{parse, PathError, Point, Segment};

/// The size of the square grid the icons' [`Icon::segments`] are on.
pub const GRID: f32 = 32.0;

/// The first of the private-use characters that stand for an icon, one
/// for each in [`Icon::ALL`] order. It stays clear of the characters the
/// desktop's turning Carbon chevron (from U+10FD00), sketched fold chevron
/// (from U+10FE00) and context ring (from U+10FF00) use.
const FIRST_CODEPOINT: u32 = 0x10_F000;

/// An icon, by what it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Icon {
    /// Add or create (Carbon `add`)
    Add,
    /// Close or remove (`close`)
    Close,
    /// Send a message (`send`)
    Send,
    /// Stop a run (`stop`)
    Stop,
    /// Edit (`edit`)
    Edit,
    /// Copy (`copy`)
    Copy,
    /// A closed folder: a project (`folder`)
    Folder,
    /// An open folder (`folder--open`)
    FolderOpen,
    /// The inbox, mail between agents (`email`)
    Inbox,
    /// Archived things (`archive`)
    Archive,
    /// Tools, the bench (`tools`)
    Tools,
    /// Integrations (`plug`)
    Plug,
    /// The host computer (`screen`)
    Computer,
    /// A menu, the side panel toggle (`menu`)
    Menu,
    /// Maximize a panel (`maximize`)
    Maximize,
    /// Put a maximized panel back (`minimize`)
    Restore,
    /// Runs in the cloud (`cloud`)
    Cloud,
    /// The Home app, in the dock (`home`)
    Home,
    /// Attach a file (`attachment`)
    Attach,
    /// A file (`document`)
    File,
    /// An image (`image`)
    Image,
    /// Settings (`settings`)
    Settings,
    /// Search (`search`)
    Search,
    /// An agent (`bot`)
    Agent,
    /// A key, for secrets (`password`)
    Key,
    /// Shut down, restart or force quit the app (`power`)
    Power,
    /// The user, their profile (`user`)
    User,
    /// Minus, fold (`subtract`)
    Subtract,
    /// The fold chevron of a folded heading, pointing right
    /// (`chevron--right`)
    FoldClosed,
    /// The fold chevron of an open heading, pointing down (`chevron--down`)
    FoldOpen,
    /// What ends a menu row that opens a submenu (`chevron--right`)
    Submenu,
    /// This machine, where a local agent runs (`laptop`)
    Laptop,
    /// Hold something running, such as a queue (Carbon `pause`)
    Pause,
    /// Start or resume something held (Carbon `play`)
    Play,
    /// Delete or clear (Carbon `trash-can`)
    TrashCan,
    /// Done, such as a copy button once it copied (Carbon `checkmark`)
    Checkmark,
    /// Something live, running now: the PROCESSES tab (Carbon `activity`)
    Activity,
    /// Opens a page outside the app, such as a PR on GitHub: a bare
    /// arrow up and to the right, no box around it (Carbon
    /// `arrow--up-right`)
    Launch,
    /// A git branch: where an agent's work goes (Carbon `branch`)
    Branch,
    /// The ignition: what starts a workflow (Carbon `flash`)
    Ignition,
    /// Running now, part done (Carbon `in-progress`)
    InProgress,
    /// Finished and worked, such as a run (Carbon `checkmark--outline`)
    Succeeded,
    /// Finished and failed (Carbon `misuse--outline`)
    Failed,
    /// Waiting for its turn (Carbon `pending`)
    Pending,
    /// Never run, or stopped before it ended (Carbon `circle-dash`)
    Idle,
    /// A node's pin, where a wire starts or ends (Carbon `dot-mark`)
    Pin,
    /// The head of a wire, where it enters its target (Carbon `caret--right`)
    WireEnd,
    /// Back to the list a detail came from (Carbon `arrow--left`)
    Back,
}

impl Icon {
    /// Every icon, in the order of their codepoints.
    pub const ALL: [Self; 48] = [
        Self::Add,
        Self::Close,
        Self::Send,
        Self::Stop,
        Self::Edit,
        Self::Copy,
        Self::Folder,
        Self::FolderOpen,
        Self::Inbox,
        Self::Archive,
        Self::Tools,
        Self::Plug,
        Self::Computer,
        Self::Menu,
        Self::Maximize,
        Self::Restore,
        Self::Cloud,
        Self::Home,
        Self::Attach,
        Self::File,
        Self::Image,
        Self::Settings,
        Self::Search,
        Self::Agent,
        Self::Key,
        Self::Power,
        Self::User,
        Self::Subtract,
        Self::FoldClosed,
        Self::FoldOpen,
        Self::Submenu,
        Self::Laptop,
        Self::Pause,
        Self::Play,
        Self::TrashCan,
        Self::Checkmark,
        Self::Activity,
        Self::Launch,
        Self::Branch,
        Self::Ignition,
        Self::InProgress,
        Self::Succeeded,
        Self::Failed,
        Self::Pending,
        Self::Idle,
        Self::Pin,
        Self::WireEnd,
        Self::Back,
    ];

    /// The plain Unicode glyph a terminal draws for the icon.
    #[must_use]
    pub const fn fallback(self) -> &'static str {
        match self {
            Self::Add | Self::Attach => "+",
            Self::Close => "✕",
            Self::Send => "→",
            Self::Stop => "■",
            Self::Edit => "✎",
            Self::Copy => "⧉",
            Self::Folder => "🗀",
            Self::FolderOpen => "🗁",
            Self::Inbox => "✉",
            Self::Archive => "📦",
            Self::Tools => "🔧",
            Self::Plug => "🔌",
            Self::Computer => "🖥",
            Self::Menu => "☰",
            Self::Maximize => "⤢",
            Self::Restore => "⤡",
            Self::Cloud => "☁",
            Self::Home => "⌂",
            Self::File => "🗎",
            Self::Image => "🖼",
            Self::Settings => "⚙",
            Self::Search => "⌕",
            Self::Agent => "@",
            Self::Key => "⚿",
            Self::Power => "⏻",
            Self::User => "☺",
            Self::Subtract => "—",
            Self::FoldClosed => "▸",
            Self::FoldOpen => "▾",
            Self::Submenu => "›",
            Self::Laptop => "💻",
            Self::Pause => "⏸",
            Self::Play => "▶",
            Self::TrashCan => "⌫",
            Self::Checkmark => "✓",
            Self::Activity => "∿",
            Self::Launch => "↗",
            Self::Branch => "⎇",
            Self::Ignition => "\u{26a1}",
            Self::InProgress => "\u{25d0}",
            Self::Succeeded => "\u{2714}",
            Self::Failed => "\u{2717}",
            Self::Pending => "\u{22ef}",
            Self::Idle => "\u{25cb}",
            Self::Pin => "\u{25cf}",
            Self::WireEnd => "\u{25b8}",
            Self::Back => "\u{2190}",
        }
    }

    /// What a front end that draws icons itself writes for the icon:
    /// its [`Icon::codepoint`], with a space after it where the
    /// [`Icon::fallback`] is two columns wide, so either takes the same
    /// columns. The icon is drawn across the codepoint's cell and the
    /// next, which must be blank.
    #[must_use]
    pub const fn hosted(self) -> &'static str {
        match self {
            Self::Add => "\u{10F000}",
            Self::Close => "\u{10F001}",
            Self::Send => "\u{10F002}",
            Self::Stop => "\u{10F003}",
            Self::Edit => "\u{10F004}",
            Self::Copy => "\u{10F005}",
            Self::Folder => "\u{10F006}",
            Self::FolderOpen => "\u{10F007}",
            Self::Inbox => "\u{10F008}",
            Self::Archive => "\u{10F009} ",
            Self::Tools => "\u{10F00A} ",
            Self::Plug => "\u{10F00B} ",
            Self::Computer => "\u{10F00C}",
            Self::Menu => "\u{10F00D}",
            Self::Maximize => "\u{10F00E}",
            Self::Restore => "\u{10F00F}",
            Self::Cloud => "\u{10F010}",
            Self::Home => "\u{10F011}",
            Self::Attach => "\u{10F012}",
            Self::File => "\u{10F013}",
            Self::Image => "\u{10F014}",
            Self::Settings => "\u{10F015}",
            Self::Search => "\u{10F016}",
            Self::Agent => "\u{10F017}",
            Self::Key => "\u{10F018}",
            Self::Power => "\u{10F019}",
            Self::User => "\u{10F01A}",
            Self::Subtract => "\u{10F01B}",
            Self::FoldClosed => "\u{10F01C}",
            Self::FoldOpen => "\u{10F01D}",
            Self::Submenu => "\u{10F01E}",
            Self::Laptop => "\u{10F01F} ",
            Self::Pause => "\u{10F020}",
            Self::Play => "\u{10F021}",
            Self::TrashCan => "\u{10F022}",
            Self::Checkmark => "\u{10F023}",
            Self::Activity => "\u{10F024}",
            Self::Launch => "\u{10F025}",
            Self::Branch => "\u{10F026}",
            Self::Ignition => "\u{10F027} ",
            Self::InProgress => "\u{10F028}",
            Self::Succeeded => "\u{10F029}",
            Self::Failed => "\u{10F02A}",
            Self::Pending => "\u{10F02B}",
            Self::Idle => "\u{10F02C}",
            Self::Pin => "\u{10F02D}",
            Self::WireEnd => "\u{10F02E}",
            Self::Back => "\u{10F02F}",
        }
    }

    /// [`Icon::hosted`] when the front end draws icons itself, else
    /// [`Icon::fallback`].
    #[must_use]
    pub const fn glyph(self, hosted: bool) -> &'static str {
        if hosted {
            self.hosted()
        } else {
            self.fallback()
        }
    }

    /// The private-use character that stands for the icon.
    #[must_use]
    pub const fn codepoint(self) -> char {
        match char::from_u32(FIRST_CODEPOINT + self as u32) {
            Some(c) => c,
            // Unreachable: every icon's codepoint is in plane 16.
            None => char::REPLACEMENT_CHARACTER,
        }
    }

    /// The icon `c` stands for, when it is one's [`Icon::codepoint`].
    #[must_use]
    pub fn from_char(c: char) -> Option<Self> {
        let index = u32::from(c).checked_sub(FIRST_CODEPOINT)?;
        Self::ALL.get(usize::try_from(index).ok()?).copied()
    }

    /// The name of the Carbon icon drawn.
    #[must_use]
    pub const fn carbon_name(self) -> &'static str {
        match self {
            Self::Add => "add",
            Self::Close => "close",
            Self::Send => "send",
            Self::Stop => "stop",
            Self::Edit => "edit",
            Self::Copy => "copy",
            Self::Folder => "folder",
            Self::FolderOpen => "folder--open",
            Self::Inbox => "email",
            Self::Archive => "archive",
            Self::Tools => "tools",
            Self::Plug => "plug",
            Self::Computer => "screen",
            Self::Menu => "menu",
            Self::Maximize => "maximize",
            Self::Restore => "minimize",
            Self::Cloud => "cloud",
            Self::Home => "home",
            Self::Attach => "attachment",
            Self::File => "document",
            Self::Image => "image",
            Self::Settings => "settings",
            Self::Search => "search",
            Self::Agent => "bot",
            Self::Key => "password",
            Self::Power => "power",
            Self::User => "user",
            Self::Subtract => "subtract",
            Self::FoldClosed | Self::Submenu => "chevron--right",
            Self::FoldOpen => "chevron--down",
            Self::Laptop => "laptop",
            Self::Pause => "pause",
            Self::Play => "play",
            Self::TrashCan => "trash-can",
            Self::Checkmark => "checkmark",
            Self::Activity => "activity",
            Self::Launch => "arrow--up-right",
            Self::Branch => "branch",
            Self::Ignition => "flash",
            Self::InProgress => "in-progress",
            Self::Succeeded => "checkmark--outline",
            Self::Failed => "misuse--outline",
            Self::Pending => "pending",
            Self::Idle => "circle-dash",
            Self::Pin => "dot-mark",
            Self::WireEnd => "caret--right",
            Self::Back => "arrow--left",
        }
    }

    /// Carbon's path data for the icon, one string per `<path>`.
    const fn data(self) -> &'static [&'static str] {
        match self {
            Self::Add => carbon::ADD,
            Self::Close => carbon::CLOSE,
            Self::Send => carbon::SEND,
            Self::Stop => carbon::STOP,
            Self::Edit => carbon::EDIT,
            Self::Copy => carbon::COPY,
            Self::Folder => carbon::FOLDER,
            Self::FolderOpen => carbon::FOLDER_OPEN,
            Self::Inbox => carbon::INBOX,
            Self::Archive => carbon::ARCHIVE,
            Self::Tools => carbon::TOOLS,
            Self::Plug => carbon::PLUG,
            Self::Computer => carbon::COMPUTER,
            Self::Menu => carbon::MENU,
            Self::Maximize => carbon::MAXIMIZE,
            Self::Restore => carbon::RESTORE,
            Self::Cloud => carbon::CLOUD,
            Self::Home => carbon::HOME,
            Self::Attach => carbon::ATTACH,
            Self::File => carbon::FILE,
            Self::Image => carbon::IMAGE,
            Self::Settings => carbon::SETTINGS,
            Self::Search => carbon::SEARCH,
            Self::Agent => carbon::AGENT,
            Self::Key => carbon::KEY,
            Self::Power => carbon::POWER,
            Self::User => carbon::USER,
            Self::Subtract => carbon::SUBTRACT,
            Self::FoldClosed | Self::Submenu => carbon::CHEVRON_RIGHT,
            Self::FoldOpen => carbon::CHEVRON_DOWN,
            Self::Laptop => carbon::LAPTOP,
            Self::Pause => carbon::PAUSE,
            Self::Play => carbon::PLAY,
            Self::TrashCan => carbon::TRASH_CAN,
            Self::Checkmark => carbon::CHECKMARK,
            Self::Activity => carbon::ACTIVITY,
            Self::Launch => carbon::ARROW_UP_RIGHT,
            Self::Branch => carbon::BRANCH,
            Self::Ignition => carbon::FLASH,
            Self::InProgress => carbon::IN_PROGRESS,
            Self::Succeeded => carbon::CHECKMARK_OUTLINE,
            Self::Failed => carbon::MISUSE_OUTLINE,
            Self::Pending => carbon::PENDING,
            Self::Idle => carbon::CIRCLE_DASH,
            Self::Pin => carbon::DOT_MARK,
            Self::WireEnd => carbon::CARET_RIGHT,
            Self::Back => carbon::ARROW_LEFT,
        }
    }

    /// The icon's outline on a [`GRID`]-unit square, y down, to be
    /// filled with the nonzero rule.
    ///
    /// The path data is generated and every icon's is checked to parse
    /// by this module's tests, so none is ever skipped in practice.
    #[must_use]
    pub fn segments(self) -> Vec<Segment> {
        self.data()
            .iter()
            .filter_map(|data| parse(data).ok())
            .flatten()
            .collect()
    }
}

#[cfg(test)]
mod tests;
