//! Markdown destinations and their presentation in chat.

use super::{channel_mention, link_style, Inline, Presentation, Style};

impl Inline<'_> {
    /// Desktop links only the address in `description (URL)`; terminal
    /// links the label too. Internal mentions still link their label.
    pub(super) fn push_link(&mut self, link: &Link<'_>, style: Style) {
        let label_style = link_style(style, self.theme);
        if link.is_image && self.source.is_none() {
            self.push_display("[image] ", style.fg(self.theme.colors.muted));
        }
        let target = self.new_link(link.url);
        let desktop_web = self.presentation == Presentation::Desktop
            && target.is_some()
            && link.url.split_once(':').is_some_and(|(scheme, _)| {
                scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
            });
        if link.label.is_empty() || (desktop_web && link.label == link.url) {
            self.push_in(target, |parser| parser.push(link.url, label_style));
            return;
        }
        // Even a label with a rejected destination is not ordinary prose.
        let codes = self.codes.take();
        let presentation = self.presentation;
        let description_style = if desktop_web {
            self.presentation = Presentation::DesktopDescription;
            style
        } else {
            label_style
        };
        self.push_in(target, |parser| parser.parse(link.label, description_style));
        self.presentation = presentation;
        self.codes = codes;
        // The destination is present in the source even when the renderer
        // elides it (channel mentions and URLs used as their own label).
        if self.source.is_some() {
            self.push_in(target, |parser| parser.push(link.url, label_style));
            return;
        }
        let shown = channel_mention::channel_id(link.url).is_none();
        if shown && !link.url.is_empty() && link.url != link.label {
            let muted = style.fg(self.theme.colors.muted);
            let delimiters = if desktop_web { style } else { muted };
            self.push_display(" (", delimiters);
            self.push_in(target, |parser| parser.push(link.url, muted));
            self.push_display(")", delimiters);
        }
    }
}

pub(super) struct Link<'a> {
    label: &'a str,
    url: &'a str,
    is_image: bool,
    pub(super) end: usize,
}

/// `[label](url "title")` or `![alt](url)` starting at `i`.
pub(super) fn link(text: &str, i: usize) -> Option<Link<'_>> {
    let bytes = text.as_bytes();
    let is_image = bytes[i] == b'!';
    let open = if is_image { i + 1 } else { i };
    if bytes.get(open) != Some(&b'[') {
        return None;
    }
    let label_end = matching(bytes, open, b'[', b']')?;
    if bytes.get(label_end + 1) != Some(&b'(') {
        return None;
    }
    let url_end = matching(bytes, label_end + 1, b'(', b')')?;
    let target = text[label_end + 2..url_end].trim();
    let url = target.split_whitespace().next().unwrap_or(target);
    let url = url
        .strip_prefix('<')
        .and_then(|u| u.strip_suffix('>'))
        .unwrap_or(url);
    Some(Link {
        label: &text[open + 1..label_end],
        url,
        is_image,
        end: url_end + 1,
    })
}

/// Index of the bracket closing the one at `open`, honoring nesting and
/// backslash escapes.
fn matching(bytes: &[u8], open: usize, open_byte: u8, close_byte: u8) -> Option<usize> {
    let mut depth = 0usize;
    let mut j = open;
    while j < bytes.len() {
        match bytes[j] {
            b'\\' => j += 1,
            b if b == open_byte => depth += 1,
            b if b == close_byte => {
                depth -= 1;
                if depth == 0 {
                    return Some(j);
                }
            }
            _ => {}
        }
        j += 1;
    }
    None
}

/// `<https://example.com>`: the URL and the index past `>`.
pub(super) fn autolink(text: &str, i: usize) -> Option<(&str, usize)> {
    let rest = &text[i + 1..];
    let close = rest.find('>')?;
    let url = &rest[..close];
    let is_url = ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| url.starts_with(scheme))
        && !url.contains(char::is_whitespace);
    is_url.then_some((url, i + 1 + close + 1))
}
