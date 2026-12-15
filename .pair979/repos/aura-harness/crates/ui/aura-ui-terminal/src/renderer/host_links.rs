//! The HOST tab's LINKS section: the live preview links of the host on
//! screen, right under its title, each a line the pointer opens.
//!
//! ```text
//! LINKS
//!   web       web-aura-re36-3f9c.boxd.sh · 5173
//!   api       localhost:3000 · 3000 · by RUS2
//! ```
//!
//! A line shows the link's address without its query, so a cloud link's
//! token never shows on screen; a click opens the whole URL.

use crate::components::Info;
use crate::host::HostView;
use ratatui::layout::Rect;

/// Draw `view`'s links into `info`, the one at `hovered` underlined;
/// returns each link's line in the document with its URL.
pub(super) fn link_section(
    info: &mut Info<'_>,
    view: &HostView,
    hovered: Option<usize>,
) -> Vec<(usize, String)> {
    if view.links.is_empty() && view.links_note.is_none() {
        return Vec::new();
    }
    info.section("LINKS", view.links_note.as_deref());
    view.links
        .iter()
        .enumerate()
        .map(|(index, link)| {
            let by = link
                .by
                .as_ref()
                .map(|by| format!(" · by {by}"))
                .unwrap_or_default();
            let value = format!("{} · {}{by}", shown(&link.url), link.port);
            let line = info.link_fact(&link.label, &value, hovered == Some(index));
            (line, link.url.clone())
        })
        .collect()
}

/// `url` without its scheme, query, fragment or trailing `/`.
fn shown(url: &str) -> &str {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url);
    let end = rest.find(['?', '#']).unwrap_or(rest.len());
    rest[..end].trim_end_matches('/')
}

/// Where each of `links` is on screen: the document from line `first`,
/// `visible` lines of it, drawn in `text`. Links scrolled off are left
/// out.
pub(super) fn link_areas(
    links: Vec<(usize, String)>,
    first: usize,
    visible: usize,
    text: Rect,
) -> Vec<(Rect, String)> {
    links
        .into_iter()
        .filter_map(|(line, url)| {
            let row = line.checked_sub(first).filter(|&row| row < visible)?;
            let y = text.y + u16::try_from(row).ok()?;
            Some((Rect::new(text.x, y, text.width, 1), url))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::HostLink;
    use crate::Theme;

    fn link(label: &str, url: &str, by: Option<&str>) -> HostLink {
        HostLink {
            label: label.into(),
            url: url.into(),
            port: 5173,
            by: by.map(Into::into),
        }
    }

    #[test]
    fn a_link_shows_its_address_without_its_token() {
        let theme = Theme::cyber();
        let mut info = Info::new(80, &theme);
        let view = HostView {
            links: vec![
                link(
                    "web",
                    "https://web-aura-ab.boxd.sh/?aura_preview=secret",
                    None,
                ),
                link("api", "http://localhost:5173", Some("RUS2")),
            ],
            ..HostView::default()
        };
        let spots = link_section(&mut info, &view, None);
        let text: Vec<String> = info
            .into_lines()
            .iter()
            .map(|line| line.spans.iter().map(|s| s.content.as_ref()).collect())
            .collect();
        let all = text.join("\n");
        assert!(all.contains("LINKS"), "{all}");
        assert!(all.contains("web-aura-ab.boxd.sh · 5173"), "{all}");
        assert!(all.contains("localhost:5173 · 5173 · by RUS2"), "{all}");
        assert!(!all.contains("secret"), "{all}");
        assert_eq!(spots.len(), 2);
        assert!(spots[0].1.ends_with("aura_preview=secret"));
        assert!(text[spots[1].0].contains("api"));
    }

    #[test]
    fn no_links_draw_nothing_and_scrolled_off_links_have_no_area() {
        let theme = Theme::cyber();
        let mut info = Info::new(80, &theme);
        assert!(link_section(&mut info, &HostView::default(), None).is_empty());
        assert_eq!(info.line_count(), 0);
        let text = Rect::new(2, 10, 30, 5);
        let areas = link_areas(vec![(1, "a".into()), (9, "b".into())], 0, 5, text);
        assert_eq!(areas, vec![(Rect::new(2, 11, 30, 1), "a".to_string())]);
    }
}
