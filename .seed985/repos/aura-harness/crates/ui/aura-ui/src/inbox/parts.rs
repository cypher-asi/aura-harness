//! An inbox message taken apart for a chat to draw: who sent it, what
//! about, and what it says, without the header and naming line written
//! for the model.

use super::{fold, kind_named, sender, InboxKind};

/// What a line of a report back opens with: `<task_report todo_id=…/>`,
/// which moves the coordinator's todos on and is not for people.
const REPORT_OPEN: &str = "<task_report ";

/// An inbox message as a chat draws it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Parts<'a> {
    pub kind: InboxKind,
    /// The sender's code, as its naming line says (`RE36` for `from
    /// RE36, Reviewer`); `None` when the line names nobody or the first
    /// line does not open with it
    pub from: Option<&'a str>,
    /// What it is about: the first line past `RE36 replied: ` or
    /// `PRC1: `, or the whole first line when `from` is `None`
    pub subject: &'a str,
    /// Everything after the naming line, trimmed; may be empty
    pub body: &'a str,
}

impl InboxKind {
    /// The word a chat puts between the sender and the subject:
    /// `replied`, `assigned` or `wrote`.
    #[must_use]
    pub const fn verb(self) -> &'static str {
        match self {
            Self::Reply => "replied",
            Self::Assignment => "assigned",
            Self::Request => "wrote",
        }
    }
}

/// `text` taken apart when it is an inbox message (see [`fold`]);
/// `None` for any other text.
#[must_use]
pub fn parts(text: &str) -> Option<Parts<'_>> {
    let folded = fold(text)?;
    let code = sender(text)
        .and_then(|from| from.split(',').next())
        .map(str::trim)
        .filter(|code| !code.is_empty());
    let said = |code: &str| match folded.kind {
        InboxKind::Reply => format!("{code} replied: "),
        InboxKind::Assignment | InboxKind::Request => format!("{code}: "),
    };
    let named = code.and_then(|code| {
        let subject = folded.summary.strip_prefix(said(code).as_str())?;
        Some((code, subject))
    });
    let (from, subject) = match named {
        Some((code, subject)) => (Some(code), subject.trim()),
        None => (None, folded.summary.trim()),
    };
    Some(Parts {
        kind: folded.kind,
        from,
        subject,
        body: body_of(text),
    })
}

/// What comes after the naming line among `text`'s first three lines,
/// trimmed.
fn body_of(text: &str) -> &str {
    let mut at = 0;
    for line in text.split_inclusive('\n').take(3) {
        at += line.len();
        if kind_named(line.trim_end()).is_some() {
            return text.get(at..).unwrap_or_default().trim();
        }
    }
    ""
}

impl Parts<'_> {
    /// The body as a chat shows it: report lines for the model
    /// (`<task_report …/>`) outside code fences left out, and the blank
    /// lines they leave at the end.
    #[must_use]
    pub fn shown_body(&self) -> String {
        let mut fenced = false;
        let mut kept: Vec<&str> = Vec::new();
        for line in self.body.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("```") {
                fenced = !fenced;
            }
            let report = trimmed.starts_with(REPORT_OPEN) && trimmed.ends_with("/>");
            if fenced || !report {
                kept.push(line);
            }
        }
        while kept.last().is_some_and(|line| line.trim().is_empty()) {
            kept.pop();
        }
        kept.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::super::{header, HARNESS_LABEL};
    use super::*;

    #[test]
    fn a_reply_is_its_sender_verb_subject_and_body() {
        let text = format!(
            "{}\n\nAll green.",
            header(
                InboxKind::Reply,
                "9",
                "ENG19",
                "engineer",
                "Check the deploy"
            )
        );
        let parts = parts(&text).expect("an inbox message");
        assert_eq!(parts.kind, InboxKind::Reply);
        assert_eq!(parts.from, Some("ENG19"));
        assert_eq!(parts.kind.verb(), "replied");
        assert_eq!(parts.subject, "Check the deploy");
        assert_eq!(parts.body, "All green.");
    }

    #[test]
    fn an_assignment_after_a_label_drops_the_code_and_colon() {
        let text = format!(
            "{HARNESS_LABEL}{}\nFix the last token.",
            header(InboxKind::Assignment, "3f", "PRC1", "lead", "Fix it")
        );
        let parts = parts(&text).expect("an inbox message");
        assert_eq!((parts.from, parts.subject), (Some("PRC1"), "Fix it"));
        assert_eq!(parts.kind.verb(), "assigned");
        assert_eq!(parts.body, "Fix the last token.");
        assert_eq!(InboxKind::Request.verb(), "wrote");
    }

    #[test]
    fn a_first_line_that_does_not_name_the_sender_is_the_subject_whole() {
        let text = "Something else\n(inbox message 4 from RE36, Reviewer)";
        let parts = parts(text).expect("an inbox message");
        assert_eq!(parts.from, None);
        assert_eq!(parts.subject, "Something else");
        assert_eq!(parts.body, "");
        assert_eq!(super::parts("just a prompt"), None);
    }

    #[test]
    fn the_shown_body_leaves_report_lines_out_except_in_code() {
        let text = "RE36 replied: Done\n(inbox reply 7 from RE36, Reviewer)\n\nAll green.\n\
                    ```\n<task_report todo_id=\"a\" ok=\"true\"/>\n```\n\
                    <task_report todo_id=\"t1\" ok=\"true\" pushed=\"aura/x\"/>\n";
        let parts = parts(text).expect("an inbox message");
        assert_eq!(
            parts.shown_body(),
            "All green.\n```\n<task_report todo_id=\"a\" ok=\"true\"/>\n```"
        );
    }
}
