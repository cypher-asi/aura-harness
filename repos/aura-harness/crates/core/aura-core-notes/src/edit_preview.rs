//! What the sidekick's `edit_note` call will do, read while its
//! arguments still stream in as partial JSON, for the editor's preview
//! (a ghost layer outside undo and autosave, `docs/notes.md`).
//!
//! The arguments are read leniently ([`read_partial`]): a string cut
//! off mid-way is kept as far as it got, and anything past a broken
//! token is ignored. From those, [`ghost`] says which stretches of the
//! note the call replaces and with what, as far as it can tell yet:
//!
//! - `str_replace`: once `old_str` occurs exactly once (or, while it is
//!   still streaming, once what has come of it does), that stretch, and
//!   `new_str` as far as it has come.
//! - `replace_all`: every match of a complete `old_str`.
//! - `append`: `text` at the end, on a line of its own, as
//!   [`crate::edit_ops::plan`] would add it.
//!
//! Nothing is shown when it can't tell: no command yet, an empty or
//! unmatched anchor, or an ambiguous `str_replace`.

use std::ops::Range;

/// Most stretches a `replace_all` preview shows.
pub const GHOST_LIMIT: usize = 100;

/// A string argument as far as it has streamed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Partial {
    /// The text so far, escapes decoded
    pub value: String,
    /// Whether its closing quote came
    pub complete: bool,
}

/// The string arguments of an `edit_note` call so far.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PartialEdit {
    pub command: Option<Partial>,
    pub old_str: Option<Partial>,
    pub new_str: Option<Partial>,
    pub text: Option<Partial>,
}

/// One stretch the call replaces: `old` (bytes of the note) and what
/// replaces it so far. An insertion has an empty `old`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GhostEdit {
    pub old: Range<usize>,
    pub new: String,
}

/// What `edit_note`'s arguments `args`, maybe cut short, will do to
/// `text`: stretches sorted and apart; `None` when it can't tell yet.
#[must_use]
pub fn ghost(text: &str, args: &str) -> Option<Vec<GhostEdit>> {
    let edit = read_partial(args);
    let command = edit.command.filter(|command| command.complete)?;
    let new = edit.new_str.map(|new| new.value).unwrap_or_default();
    match command.value.as_str() {
        "append" => {
            let added = edit.text.filter(|added| !added.value.is_empty())?;
            let mut insert = String::new();
            if !text.is_empty() && !text.ends_with('\n') {
                insert.push('\n');
            }
            insert.push_str(&added.value);
            Some(vec![GhostEdit {
                old: text.len()..text.len(),
                new: insert,
            }])
        }
        "str_replace" => {
            let old = edit.old_str.filter(|old| !old.value.is_empty())?;
            let mut found = text.match_indices(old.value.as_str()).map(|(at, _)| at);
            let at = found.next()?;
            if found.next().is_some() {
                return None;
            }
            Some(vec![GhostEdit {
                old: at..at + old.value.len(),
                new,
            }])
        }
        "replace_all" => {
            let old = edit
                .old_str
                .filter(|old| old.complete && !old.value.is_empty())?;
            let edits: Vec<GhostEdit> = text
                .match_indices(old.value.as_str())
                .take(GHOST_LIMIT)
                .map(|(at, _)| GhostEdit {
                    old: at..at + old.value.len(),
                    new: new.clone(),
                })
                .collect();
            (!edits.is_empty()).then_some(edits)
        }
        _ => None,
    }
}

/// The string arguments of `args`, a JSON object maybe cut short.
#[must_use]
pub fn read_partial(args: &str) -> PartialEdit {
    let mut edit = PartialEdit::default();
    let mut reader = Reader {
        chars: args.char_indices().peekable(),
    };
    reader.skip_space();
    if !reader.eat('{') {
        return edit;
    }
    loop {
        reader.skip_space();
        if !reader.eat('"') {
            return edit;
        }
        let key = reader.string();
        if !key.complete {
            return edit;
        }
        reader.skip_space();
        if !reader.eat(':') {
            return edit;
        }
        reader.skip_space();
        if reader.eat('"') {
            let value = reader.string();
            let done = !value.complete;
            let slot = match key.value.as_str() {
                "command" => Some(&mut edit.command),
                "old_str" => Some(&mut edit.old_str),
                "new_str" => Some(&mut edit.new_str),
                "text" => Some(&mut edit.text),
                _ => None,
            };
            if let Some(slot) = slot {
                *slot = Some(value);
            }
            if done {
                return edit;
            }
        } else if !reader.skip_value() {
            return edit;
        }
        reader.skip_space();
        if !reader.eat(',') {
            return edit;
        }
    }
}

/// A cursor over the arguments' chars.
struct Reader<'a> {
    chars: std::iter::Peekable<std::str::CharIndices<'a>>,
}

impl Reader<'_> {
    fn skip_space(&mut self) {
        while self.chars.next_if(|(_, c)| c.is_whitespace()).is_some() {}
    }

    fn eat(&mut self, want: char) -> bool {
        self.chars.next_if(|(_, c)| *c == want).is_some()
    }

    /// The rest of a string whose opening quote was eaten.
    fn string(&mut self) -> Partial {
        let mut value = String::new();
        while let Some((_, c)) = self.chars.next() {
            match c {
                '"' => {
                    return Partial {
                        value,
                        complete: true,
                    }
                }
                '\\' => match self.escape() {
                    Some(decoded) => value.push(decoded),
                    None => break,
                },
                c => value.push(c),
            }
        }
        Partial {
            value,
            complete: false,
        }
    }

    /// The char an escape stands for, its backslash eaten; `None` when
    /// it is cut short.
    fn escape(&mut self) -> Option<char> {
        let (_, c) = self.chars.next()?;
        Some(match c {
            'n' => '\n',
            't' => '\t',
            'r' => '\r',
            'b' => '\u{8}',
            'f' => '\u{c}',
            'u' => return self.unicode(),
            other => other,
        })
    }

    /// A `\uXXXX` escape, with a low surrogate after a high one.
    fn unicode(&mut self) -> Option<char> {
        let high = self.hex4()?;
        if !(0xD800..0xDC00).contains(&high) {
            return Some(char::from_u32(high).unwrap_or(char::REPLACEMENT_CHARACTER));
        }
        if !(self.eat('\\') && self.eat('u')) {
            return None;
        }
        let low = self.hex4()?;
        let code = 0x10000 + ((high - 0xD800) << 10) + low.checked_sub(0xDC00)?;
        Some(char::from_u32(code).unwrap_or(char::REPLACEMENT_CHARACTER))
    }

    fn hex4(&mut self) -> Option<u32> {
        let mut code = 0;
        for _ in 0..4 {
            let (_, c) = self.chars.next()?;
            code = code * 16 + c.to_digit(16)?;
        }
        Some(code)
    }

    /// Skip a value that isn't a string: a number, a literal, an array or
    /// an object. `false` when the arguments end inside it.
    fn skip_value(&mut self) -> bool {
        let mut depth = 0usize;
        while let Some(&(_, c)) = self.chars.peek() {
            match c {
                '"' => {
                    self.chars.next();
                    if !self.string().complete {
                        return false;
                    }
                    continue;
                }
                '{' | '[' => depth += 1,
                '}' | ']' if depth == 0 => return true,
                '}' | ']' => depth -= 1,
                ',' if depth == 0 => return true,
                _ => {}
            }
            self.chars.next();
        }
        false
    }
}

#[cfg(test)]
mod tests;
