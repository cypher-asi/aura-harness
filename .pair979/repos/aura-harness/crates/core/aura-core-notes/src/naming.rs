//! A note's file name. A new note is named after the day it is made
//! (`2026-12-09.md`, then `2026-12-09 2.md`), and renamed once, from its
//! first line, when that line first has words. A name the user picked is
//! never changed.

/// Longest name taken from a first line, in characters, before `.md`.
pub const MAX_TITLE_CHARS: usize = 80;

/// A calendar day, as the caller's clock and time zone see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoteDate {
    /// The year, such as 2026
    pub year: i32,
    /// 1 to 12
    pub month: u8,
    /// 1 to 31
    pub day: u8,
}

/// The name of a new note made on `date`: the first of `2026-12-09.md`,
/// `2026-12-09 2.md`, ... that `taken` says is free.
#[must_use]
pub fn new_note_name(date: NoteDate, taken: impl Fn(&str) -> bool) -> String {
    let stem = format!("{:04}-{:02}-{:02}", date.year, date.month, date.day);
    free_name(&stem, "md", taken)
}

/// The first of `stem.ext`, `stem 2.ext`, `stem 3.ext`, ... that `taken`
/// says is free.
#[must_use]
pub fn free_name(stem: &str, ext: &str, taken: impl Fn(&str) -> bool) -> String {
    let first = format!("{stem}.{ext}");
    if !taken(&first) {
        return first;
    }
    (2_u32..)
        .map(|n| format!("{stem} {n}.{ext}"))
        .find(|name| !taken(name))
        .unwrap_or(first)
}

/// Whether `name` is still a dated name, and so may be renamed from the
/// note's first line.
#[must_use]
pub fn is_dated_name(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".md") else {
        return false;
    };
    let (date, count) = match stem.split_once(' ') {
        Some((date, count)) => (date, Some(count)),
        None => (stem, None),
    };
    let date_ok = date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    date_ok && count.is_none_or(|c| !c.is_empty() && c.bytes().all(|b| b.is_ascii_digit()))
}

/// The file name `text`'s first line with words gives, without its
/// Markdown markers or characters a file name can't hold; `None` when no
/// line has words yet.
#[must_use]
pub fn name_from_first_line(text: &str) -> Option<String> {
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    let title = strip_markers(line);
    let mut clean = String::with_capacity(title.len());
    for c in title.chars() {
        if c.is_control() || "/\\:*?\"<>|".contains(c) {
            clean.push(' ');
        } else {
            clean.push(c);
        }
    }
    let words: Vec<&str> = clean.split_whitespace().collect();
    let joined: String = words.join(" ");
    let cut: String = joined.chars().take(MAX_TITLE_CHARS).collect();
    let cut = cut.trim().trim_matches('.').trim();
    (!cut.is_empty()).then(|| format!("{cut}.md"))
}

/// `line` without a heading, list, task or quote marker at its start or
/// emphasis markers in it.
fn strip_markers(line: &str) -> String {
    let mut rest = line.trim_start_matches('#').trim_start();
    rest = rest.trim_start_matches('>').trim_start();
    for marker in ["- [ ] ", "- [x] ", "- [X] ", "- ", "* ", "+ "] {
        if let Some(stripped) = rest.strip_prefix(marker) {
            rest = stripped;
            break;
        }
    }
    let mut out = rest.to_owned();
    for marker in ["**", "__", "~~", "`", "<u>", "</u>"] {
        out = out.replace(marker, "");
    }
    out.trim_matches(|c| c == '*' || c == '_').trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: NoteDate = NoteDate {
        year: 2026,
        month: 12,
        day: 9,
    };

    #[test]
    fn new_notes_are_named_after_the_day_and_never_clash() {
        assert_eq!(new_note_name(DAY, |_| false), "2026-12-09.md");
        let taken = ["2026-12-09.md", "2026-12-09 2.md"];
        assert_eq!(
            new_note_name(DAY, |name| taken.contains(&name)),
            "2026-12-09 3.md"
        );
    }

    #[test]
    fn only_dated_names_are_renamed() {
        for (name, dated) in [
            ("2026-12-09.md", true),
            ("2026-12-09 12.md", true),
            ("2026-12-09 x.md", false),
            ("2026-12-9.md", false),
            ("Plan.md", false),
            ("2026-12-09.txt", false),
        ] {
            assert_eq!(is_dated_name(name), dated, "{name}");
        }
    }

    #[test]
    fn first_lines_become_clean_names() {
        for (text, name) in [
            ("# Weekly plan\nbody", Some("Weekly plan.md")),
            ("\n\n  - [ ] Call **Ana**  \n", Some("Call Ana.md")),
            ("*Why* <u>now</u>", Some("Why now.md")),
            ("**Bold title**", Some("Bold title.md")),
            ("a/b: c?", Some("a b c.md")),
            ("...", None),
            ("   \n#  \n", None),
            ("", None),
        ] {
            assert_eq!(name_from_first_line(text).as_deref(), name, "{text:?}");
        }
        let long = "x".repeat(200);
        assert_eq!(
            name_from_first_line(&long).unwrap().len(),
            MAX_TITLE_CHARS + 3
        );
    }
}
