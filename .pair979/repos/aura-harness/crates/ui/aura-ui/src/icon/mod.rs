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

/// Every icon's [`Icon::hosted`] text, in [`Icon::ALL`] order: its
/// codepoint, and a space after it where its fallback is two columns.
const HOSTED: [&str; Icon::ALL.len()] = [
    "\u{10F000}",  // Add
    "\u{10F001}",  // Close
    "\u{10F002}",  // Send
    "\u{10F003}",  // Stop
    "\u{10F004}",  // Edit
    "\u{10F005}",  // Copy
    "\u{10F006}",  // Folder
    "\u{10F007}",  // FolderOpen
    "\u{10F008}",  // Inbox
    "\u{10F009} ", // Archive
    "\u{10F00A} ", // Tools
    "\u{10F00B} ", // Plug
    "\u{10F00C}",  // Computer
    "\u{10F00D}",  // Menu
    "\u{10F00E}",  // Maximize
    "\u{10F00F}",  // Restore
    "\u{10F010}",  // Cloud
    "\u{10F011}",  // Home
    "\u{10F012}",  // Attach
    "\u{10F013}",  // File
    "\u{10F014}",  // Image
    "\u{10F015}",  // Settings
    "\u{10F016}",  // Search
    "\u{10F017}",  // Agent
    "\u{10F018}",  // Key
    "\u{10F019}",  // Power
    "\u{10F01A}",  // User
    "\u{10F01B}",  // Subtract
    "\u{10F01C}",  // FoldClosed
    "\u{10F01D}",  // FoldOpen
    "\u{10F01E}",  // Submenu
    "\u{10F01F} ", // Laptop
    "\u{10F020}",  // Pause
    "\u{10F021}",  // Play
    "\u{10F022}",  // TrashCan
    "\u{10F023}",  // Checkmark
    "\u{10F024}",  // Activity
    "\u{10F025}",  // Launch
    "\u{10F026}",  // Branch
    "\u{10F027} ", // Ignition
    "\u{10F028}",  // InProgress
    "\u{10F029}",  // Succeeded
    "\u{10F02A}",  // Failed
    "\u{10F02B}",  // Pending
    "\u{10F02C}",  // Idle
    "\u{10F02D}",  // Pin
    "\u{10F02E}",  // WireEnd
    "\u{10F02F}",  // Back
    "\u{10F030}",  // Code
    "\u{10F031}",  // Chip
];

/// An icon, by what it means.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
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
    /// Code: the Dev app, in the dock (Carbon `code`)
    Code,
    /// A CPU or processor (`chip`)
    Chip,
}

// Terminal fallback, Carbon name and paths in codepoint order, like HOSTED.
const DETAILS: [(&str, &str, &[&str]); Icon::ALL.len()] = [
    ("+", "add", carbon::ADD),                                     // Add
    ("✕", "close", carbon::CLOSE),                                 // Close
    ("→", "send", carbon::SEND),                                   // Send
    ("■", "stop", carbon::STOP),                                   // Stop
    ("✎", "edit", carbon::EDIT),                                   // Edit
    ("⧉", "copy", carbon::COPY),                                   // Copy
    ("🗀", "folder", carbon::FOLDER),                               // Folder
    ("🗁", "folder--open", carbon::FOLDER_OPEN),                    // FolderOpen
    ("✉", "email", carbon::INBOX),                                 // Inbox
    ("📦", "archive", carbon::ARCHIVE),                            // Archive
    ("🔧", "tools", carbon::TOOLS),                                // Tools
    ("🔌", "plug", carbon::PLUG),                                  // Plug
    ("🖥", "screen", carbon::COMPUTER),                             // Computer
    ("☰", "menu", carbon::MENU),                                   // Menu
    ("⤢", "maximize", carbon::MAXIMIZE),                           // Maximize
    ("⤡", "minimize", carbon::RESTORE),                            // Restore
    ("☁", "cloud", carbon::CLOUD),                                 // Cloud
    ("⌂", "home", carbon::HOME),                                   // Home
    ("+", "attachment", carbon::ATTACH),                           // Attach
    ("🗎", "document", carbon::FILE),                               // File
    ("🖼", "image", carbon::IMAGE),                                 // Image
    ("⚙", "settings", carbon::SETTINGS),                           // Settings
    ("⌕", "search", carbon::SEARCH),                               // Search
    ("@", "bot", carbon::AGENT),                                   // Agent
    ("⚿", "password", carbon::KEY),                                // Key
    ("⏻", "power", carbon::POWER),                                 // Power
    ("☺", "user", carbon::USER),                                   // User
    ("—", "subtract", carbon::SUBTRACT),                           // Subtract
    ("▸", "chevron--right", carbon::CHEVRON_RIGHT),                // FoldClosed
    ("▾", "chevron--down", carbon::CHEVRON_DOWN),                  // FoldOpen
    ("›", "chevron--right", carbon::CHEVRON_RIGHT),                // Submenu
    ("💻", "laptop", carbon::LAPTOP),                              // Laptop
    ("⏸", "pause", carbon::PAUSE),                                 // Pause
    ("▶", "play", carbon::PLAY),                                   // Play
    ("⌫", "trash-can", carbon::TRASH_CAN),                         // TrashCan
    ("✓", "checkmark", carbon::CHECKMARK),                         // Checkmark
    ("∿", "activity", carbon::ACTIVITY),                           // Activity
    ("↗", "arrow--up-right", carbon::ARROW_UP_RIGHT),              // Launch
    ("⎇", "branch", carbon::BRANCH),                               // Branch
    ("\u{26a1}", "flash", carbon::FLASH),                          // Ignition
    ("\u{25d0}", "in-progress", carbon::IN_PROGRESS),              // InProgress
    ("\u{2714}", "checkmark--outline", carbon::CHECKMARK_OUTLINE), // Succeeded
    ("\u{2717}", "misuse--outline", carbon::MISUSE_OUTLINE),       // Failed
    ("\u{22ef}", "pending", carbon::PENDING),                      // Pending
    ("\u{25cb}", "circle-dash", carbon::CIRCLE_DASH),              // Idle
    ("\u{25cf}", "dot-mark", carbon::DOT_MARK),                    // Pin
    ("\u{25b8}", "caret--right", carbon::CARET_RIGHT),             // WireEnd
    ("\u{2190}", "arrow--left", carbon::ARROW_LEFT),               // Back
    ("\u{3bb}", "code", carbon::CODE),                             // Code
    ("▣", "chip", carbon::CHIP),                                   // Chip
];

impl Icon {
    /// Every icon, in the order of their codepoints.
    pub const ALL: [Self; 50] = [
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
        Self::Code,
        Self::Chip,
    ];

    /// The plain Unicode glyph a terminal draws for the icon.
    #[must_use]
    pub const fn fallback(self) -> &'static str {
        DETAILS[self as usize].0
    }

    /// What a front end that draws icons itself writes for the icon:
    /// its [`Icon::codepoint`], with a space after it where the
    /// [`Icon::fallback`] is two columns wide, so either takes the same
    /// columns. The icon is drawn across the codepoint's cell and the
    /// next, which must be blank.
    #[must_use]
    pub const fn hosted(self) -> &'static str {
        HOSTED[self as usize]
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
        DETAILS[self as usize].1
    }

    /// Carbon's path data for the icon, one string per `<path>`.
    const fn data(self) -> &'static [&'static str] {
        DETAILS[self as usize].2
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
