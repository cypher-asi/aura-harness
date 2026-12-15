//! A note's Markdown as the editor's decorations: styled spans for
//! headings, emphasis, code, links, tags and mentions, quotes and code
//! blocks; and in live preview, the markers hidden (`aura_core_notes::
//! markdown::concealed`) with a box, a bullet, a bar or a rule shown in
//! the place of some.

use aura_core_notes::markdown::{concealed, inline_spans, scan, BlockKind, InlineStyle, Shown};
use zui::kit::{Decorations, Hidden, Mark, Span};
use zui::style::token::*;
use zui::style::{Declarations as D, Selector as S, StyleSheet};

/// A heading's text.
pub(crate) const HEADING: &str = "note-heading";
/// Bold, italic, underlined or struck text.
pub(crate) const EMPHASIS: &str = "note-emphasis";
/// Struck text.
pub(crate) const STRIKE: &str = "note-strike";
/// Inline and fenced code.
pub(crate) const CODE: &str = "note-code";
/// Links, wiki links, tags and mentions.
pub(crate) const LINK: &str = "note-link";
/// A quote's text, and markers left showing.
pub(crate) const QUOTE: &str = "note-quote";
/// A task's box, a bullet, a quote's bar, a rule.
pub(crate) const MARK: &str = "note-mark";

/// The notes editor's rules, over the kit's.
#[must_use]
pub(crate) fn rules() -> StyleSheet {
    StyleSheet::new()
        .rule(
            S::class(HEADING),
            // The body's type: a heading style would recase the note's words.
            D::new().text(COLOR_ACCENT),
        )
        .rule(S::class(EMPHASIS), D::new().text(COLOR_TEXT))
        .rule(S::class(STRIKE), D::new().text(COLOR_TEXT_FAINT))
        .rule(
            S::class(CODE),
            D::new().text(COLOR_TEXT_MUTED).type_style(TYPE_CODE),
        )
        .rule(S::class(LINK), D::new().text(COLOR_ACCENT))
        .rule(S::class(QUOTE), D::new().text(COLOR_TEXT_MUTED))
        .rule(S::class(MARK), D::new().text(COLOR_TEXT_MUTED))
        // Underlined too, by the renderer: the kit's styles set no marks.
        .rule(S::class(super::ime::COMPOSING), D::new().text(COLOR_ACCENT))
        // Struck through too, by the renderer.
        .rule(
            S::class(super::ghost::GHOST_OLD),
            D::new().text(COLOR_TEXT_FAINT),
        )
        .rule(
            S::class(super::ghost::GHOST_NEW),
            D::new().text(COLOR_SUCCESS),
        )
        .rule(
            S::class(super::toolbar::BAR),
            D::new().fill(COLOR_SURFACE_HOVER),
        )
        .rule(S::class(super::toolbar::BUTTON), D::new().text(COLOR_TEXT))
}

/// The decorations of `text`; markers hidden when `live`.
#[must_use]
pub(crate) fn decorations(text: &str, live: bool) -> Decorations {
    let mut spans = Vec::new();
    for info in scan(text) {
        let class = match info.kind {
            BlockKind::Heading { .. } => Some(HEADING),
            BlockKind::Code | BlockKind::Fence => Some(CODE),
            BlockKind::Quote => Some(QUOTE),
            _ => None,
        };
        if let Some(class) = class {
            spans.push(Span {
                range: info.range.clone(),
                class,
            });
        }
        if !matches!(info.kind, BlockKind::Code | BlockKind::Fence) {
            let body = &text[info.marker.end..info.range.end];
            spans.extend(
                inline_spans(body, info.marker.end)
                    .into_iter()
                    .map(|span| Span {
                        class: inline_class(span.style),
                        range: span.range,
                    }),
            );
        }
    }
    let hidden = if live { hidden(text) } else { Vec::new() };
    Decorations { hidden, spans }
}

const fn inline_class(style: InlineStyle) -> &'static str {
    match style {
        InlineStyle::Bold | InlineStyle::Italic | InlineStyle::Underline => EMPHASIS,
        InlineStyle::Strike => STRIKE,
        InlineStyle::Code => CODE,
        InlineStyle::Link | InlineStyle::WikiLink | InlineStyle::Tag | InlineStyle::Mention => LINK,
    }
}

/// Live preview's hidden ranges, each widget's id its range's index.
fn hidden(text: &str) -> Vec<Hidden> {
    concealed(text)
        .into_iter()
        .enumerate()
        .map(|(index, c)| Hidden {
            widget: c.widget.map(|shown| Mark {
                id: u32::try_from(index).unwrap_or(u32::MAX),
                text: glyph(shown).to_owned(),
                class: MARK,
            }),
            range: c.range,
        })
        .collect()
}

const fn glyph(shown: Shown) -> &'static str {
    match shown {
        Shown::Checkbox { checked: true } => "☑ ",
        Shown::Checkbox { checked: false } => "☐ ",
        Shown::Bullet => "• ",
        Shown::QuoteBar => "▌ ",
        Shown::Rule => "────────",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_preview_hides_markers_and_source_shows_them() {
        let text = "## Plan\n- [ ] call **Ana**";
        let live = decorations(text, true);
        let shown: Vec<(&str, Option<&str>)> = live
            .hidden
            .iter()
            .map(|h| {
                (
                    &text[h.range.clone()],
                    h.widget.as_ref().map(|w| w.text.as_str()),
                )
            })
            .collect();
        assert_eq!(
            shown,
            [
                ("## ", None),
                ("- [ ] ", Some("☐ ")),
                ("**", None),
                ("**", None)
            ]
        );
        assert!(live
            .spans
            .iter()
            .any(|s| s.class == HEADING && s.range == (0..7)));
        assert!(live.spans.iter().any(|s| s.class == EMPHASIS));
        assert!(decorations(text, false).hidden.is_empty());
    }
}
