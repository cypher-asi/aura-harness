//! The commands and keys the help dialog lists, which the Settings
//! app's Keyboard area shows too.

/// Switching between the dock's apps.
pub(crate) const APP_KEYS: [(&str, &str); 9] = [
    (
        "Alt+Shift+H / N / P / D / S",
        "Home, Notes, Profile, Dev, Settings",
    ),
    ("/home /notes /profile /dev", "Home, Notes, Profile, Dev"),
    (
        "Notes: n N r m e Del z",
        "New, folder, rename, move, edit, trash, undo",
    ),
    ("Notes: Ctrl+K Ctrl+D", "Sidekick chat, details"),
    ("Notes: c, Ctrl+Shift+S", "Send the note to a channel"),
    ("Notes: drag a row", "Move a note or folder"),
    ("/settings [area]", "Settings, on an area"),
    ("Click the dock", "The app, bottom left"),
    ("Esc", "Profile, Dev or Settings: back"),
];

/// The commands.
pub(crate) const COMMANDS: [(&str, &str); 33] = [
    ("/help", "Show this help"),
    ("/where", "Where the app writes its own log"),
    ("/new", "New session (reset context)"),
    ("/resume [n]", "List or resume earlier sessions"),
    ("/rewind [n] [code|chat]", "Undo to before turn n"),
    ("/diff [session]", "Files changed by last turn"),
    ("/gate /compare", "Gate's table, A/B run"),
    ("/attach [path]", "Attach files to the message"),
    ("/clear", "Clear messages"),
    ("/context [text]", "Context panel (or its report)"),
    ("/compact [focus]", "Summarize older history now"),
    ("/init", "Write or improve AGENTS.md"),
    ("/todos", "Fold or open the to-do drawer"),
    ("/todos history", "Open or fold the finished to-dos (Alt+H)"),
    ("/cost", "Tokens and cost of the session"),
    ("/agent [n|name]", "Add an agent, or switch"),
    ("/agent new [name]", "Create and switch to agent"),
    ("/project", "The project's folder and agents"),
    ("/archive", "Hide the agent"),
    ("/remove-project", "Hide the project"),
    ("/agents /kernel /files", "Toggle those panels"),
    ("/graph [id]", "A run's graph"),
    ("/runs /status", "Runs, scores"),
    ("/model [opus]", "Pick the model"),
    ("/thinking [level]", "Thinking level"),
    ("/mode [name]", "How the agent works"),
    ("/approval [level]", "What asks for approval"),
    ("/plan /build [path]", "Plan mode; channel: review"),
    ("/login /whoami", "Login for cloud models, status"),
    (
        "/login <plan> [paste]",
        "Link a Claude, ChatGPT or Grok plan",
    ),
    ("/logout [plan]", "Sign out / unlink"),
    ("/expand", "Chat panel full screen"),
    ("/quit /shutdown", "Exit; or stop, check the build"),
];

/// The keys.
pub(crate) const KEYS: [(&str, &str); 22] = [
    ("Enter / Shift+Enter", "Send / new line"),
    ("@path", "Attach a file or folder"),
    ("Ctrl+V", "Paste an image (or text)"),
    ("+ / Alt+A", "Attach files (asks for a path)"),
    ("Ctrl+G", "Edit the input in $EDITOR"),
    ("$ / Esc", "Open the terminal / back to chat"),
    ("Shift+Tab", "Approval level (yolo→ask→strict)"),
    ("↑/↓", "Input lines, then history"),
    ("Ctrl+↑/↓", "Input: to its start / end"),
    ("Ctrl+N", "New project (pick its folder)"),
    ("Shift+←/→", "Panel tabs, with nothing typed"),
    ("Nothing typed", "Keys work GRAPH, TIME, LOG, BENCH"),
    ("Ctrl+A", "Select all the input's text"),
    ("Ctrl+X", "Cut the selection, else full screen"),
    ("Alt+↑/↓/1..7 Alt+T", "Agent, app, thinking level"),
    ("Click / wheel", "Open a list's row / scroll it"),
    ("Right-click", "A row's actions; cut, copy, paste"),
    ("PgUp/PgDn Ctrl+Home/End", "Scroll chat, to end"),
    ("Ctrl+O", "Expand/collapse thinking & tools"),
    ("Click", "A summary, then a step's details"),
    ("Shift+Mouse", "Select text to copy"),
    ("Ctrl+C / Ctrl+T", "Cancel or exit / stop a command"),
];

/// The keys of the dialogs, which show none themselves.
pub(crate) const DIALOG_KEYS: [(&str, &str); 6] = [
    ("Esc, click outside", "Close; deny an approval"),
    ("Type, Tab", "Models: filter, switch tab"),
    ("n ~ . Space", "Folders: new, home, hidden, pick"),
    ("←/→ Ctrl+Enter", "Channel: project, submit"),
    ("Click an image", "Open it full size"),
    ("←/→ Home/End o", "Image: previous, next, ends, open"),
];

/// The help's sections, in order: a title and its entries, each the keys
/// or command and what it does.
pub(crate) const SECTIONS: [(&str, &[(&str, &str)]); 4] = [
    ("COMMANDS", &COMMANDS),
    ("KEYS", &KEYS),
    ("APPS", &APP_KEYS),
    ("IN DIALOGS", &DIALOG_KEYS),
];
