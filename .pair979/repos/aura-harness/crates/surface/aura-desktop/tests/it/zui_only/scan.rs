//! Reading the UI's source and finding painting calls in it.

use std::path::Path;

/// Calls that paint when called by their own name: not a method of
/// something else (`pen.fill(` draws into a shape, not the window).
const FUNCTIONS: &[&str] = &["fill", "fill_round", "icon_in", "stamp"];
/// Text that paints wherever it is.
const ANYWHERE: &[&str] = &[
    "Quad::solid(",
    "Quad {",
    ".write(&mut",
    "render_widget(",
    "render_stateful_widget(",
    "set_string(",
    "set_line(",
    "set_span(",
    "cell_mut(",
    "set_symbol(",
    // Restyling a buffer's cells, which `zui_look::cell_lines::ground` does.
    "buffer.set_style(",
    "buf.set_style(",
    "buffer_mut().set_style(",
];

/// Every `.rs` file under `dir` of `root` that is not a test, by its path
/// from `root`, with its source.
pub fn sources(root: &Path, dir: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut stack = vec![root.join(dir)];
    while let Some(at) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "tests" && name != "golden" {
                    stack.push(path);
                }
            } else if is_source(&name) {
                let Ok(source) = std::fs::read_to_string(&path) else {
                    continue;
                };
                let relative = path.strip_prefix(root).unwrap_or(&path);
                out.push((relative.to_string_lossy().replace('\\', "/"), source));
            }
        }
    }
    out
}

/// Whether `name` is a source file and not a file of tests.
fn is_source(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".rs") else {
        return false;
    };
    !(stem == "tests" || stem.ends_with("_tests") || stem.starts_with("tests_"))
}

/// Whether `source` paints, outside comments and its inline tests: it
/// makes a painting call, or brings ratatui's widget traits into scope,
/// so a widget's `render` writes cells.
pub fn paints(source: &str) -> bool {
    let mut lines = source.lines().peekable();
    while let Some(line) = lines.next() {
        let code = line.split("//").next().unwrap_or_default();
        if code.trim() == "#[cfg(test)]" && lines.peek().is_some_and(|next| opens_tests(next)) {
            return false;
        }
        if ANYWHERE.iter().any(|call| calls_anywhere(code, call))
            || calls_a_function(code)
            || uses_widget_traits(code)
        {
            return true;
        }
    }
    false
}

/// Whether `line` opens an inline module of tests, which runs to the
/// file's end; `mod tests;` names a file of its own and ends nothing.
fn opens_tests(line: &str) -> bool {
    let line = line.trim();
    line.starts_with("mod tests") && !line.ends_with(';')
}

/// Whether `code` names ratatui's `Widget` or `StatefulWidget` trait,
/// whose `render` writes into a buffer.
fn uses_widget_traits(code: &str) -> bool {
    code.split(|c: char| !(c.is_alphanumeric() || c == '_'))
        .any(|word| word == "Widget" || word == "StatefulWidget")
}

/// Whether `code` holds `call`, other than defining a function of that
/// name or calling a method of its own by it (`self.set_line(`, a vim
/// buffer's line, is not a cell buffer's).
fn calls_anywhere(code: &str, call: &str) -> bool {
    code.match_indices(call).any(|(at, _)| {
        let before = &code[..at];
        !before.ends_with("fn ") && !before.ends_with("self.")
    })
}

/// Whether `code` calls one of [`FUNCTIONS`] by its own name.
fn calls_a_function(code: &str) -> bool {
    FUNCTIONS.iter().any(|name| {
        let call = format!("{name}(");
        code.match_indices(&call).any(|(at, _)| {
            let before = code[..at].chars().next_back();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.')
                && !code[..at].trim_end().ends_with("fn")
        })
    })
}
