//! Dev › Features on screen: the release feed, the widgets'
//! [`ReleaseFeed`] zui component laid out at the page body's width and
//! painted into its cells (`zui_form`), as an integration's page is.
//!
//! ```text
//! ┌──────────────────────────────────────────────────────┐
//! │ FEATURES                                             │
//! ├──────────────────────────────────────────────────────┤
//! │ feature   Dev app shows the release feed  Jun 15, 2025│
//! │           Every change that lands, newest first.     │
//! │           PR #312 · a1b2c3d · desktop                │
//! │                                                      │
//! │ bug fix   Scroll keeps its place          Jun 14, 2025│
//! ```
//!
//! The page scrolls so the picked entry shows, keeping the rows it was
//! left on otherwise; with the last entry picked, the line under it
//! (an older page loading, or failing) shows too. Each entry's rows, cut to the body, go back to the
//! shell for the pointer, by the entry's index.

use super::super::zui_form::{cells, lay_out, paint_body};
use crate::components::release_feed::{
    entry_key, feed_key, rules, FeedBody, ReleaseFeed, ReleaseFeedProps,
};
use crate::{App, Theme};
use aura_ui_widgets::zui_look;
use ratatui::{layout::Rect, Frame};
use std::time::Instant;
use zui::style::Tokens;
use zui::{Component, ViewCx};

/// Draw the feed inside `inner`, the page panel's border, and return
/// where each entry went with its index.
pub(super) fn draw(
    frame: &mut Frame,
    inner: Rect,
    app: &mut App,
    theme: &Theme,
) -> Vec<(Rect, usize)> {
    if inner.width == 0 || inner.height == 0 {
        return Vec::new();
    }
    let look = zui_look::theme(theme).extend(theme.name.clone(), &Tokens::new(), &rules());
    let props = ReleaseFeedProps {
        body: app.release_feed_body(),
        width: usize::from(inner.width),
    };
    let node = ReleaseFeed::view(&props, &(), &ViewCx::new(Instant::now(), &look));
    let whole = lay_out(&node, &look, props.width, 0);
    let height = cells(whole.bounds(&feed_key()).bottom());
    let count = entries(&props);
    // The last entry picked brings the line under it into view too.
    let picked = app
        .feed_picked()
        .map(|index| (index, whole.bounds(&entry_key(index))))
        .filter(|(_, bounds)| bounds.h > 0.0)
        .map(|(index, bounds)| {
            let bottom = if index + 1 == count {
                height
            } else {
                cells(bounds.bottom())
            };
            (cells(bounds.y), bottom)
        });
    let top = scroll_top(app.feed_scroll(), picked, height, inner.height);
    app.set_feed_scroll(top);
    let shown = lay_out(&node, &look, props.width, top);
    paint_body(frame.buffer_mut(), inner, &shown, theme);
    entry_spots(&shown, count, inner)
}

/// How many entries the page shows.
fn entries(props: &ReleaseFeedProps) -> usize {
    match &props.body {
        FeedBody::Entries(list) => list.entries.len(),
        _ => 0,
    }
}

/// The rows scrolled off the top: `was`, within what there is to show
/// (`height` rows in `rows`), moved so the picked entry, from row `y` to
/// `bottom`, shows; one taller than the page shows its top.
fn scroll_top(was: u16, picked: Option<(u16, u16)>, height: u16, rows: u16) -> u16 {
    let most = height.saturating_sub(rows);
    let top = was.min(most);
    match picked {
        Some((y, _)) if y < top => y,
        Some((y, bottom)) if bottom > top.saturating_add(rows) => {
            bottom.saturating_sub(rows).min(y).min(most)
        }
        _ => top,
    }
}

/// Each of the `count` entries' rows inside `inner`, the body's full
/// width, from `shown`, the feed laid out scrolled; an entry scrolled
/// out of the body is left out.
fn entry_spots(shown: &zui::Frame, count: usize, inner: Rect) -> Vec<(Rect, usize)> {
    (0..count)
        .filter_map(|index| {
            let bounds = shown.bounds(&entry_key(index));
            let start = cells(bounds.y.max(0.0)).min(inner.height);
            let end = cells(bounds.bottom().max(0.0)).min(inner.height);
            (bounds.h > 0.0 && end > start).then(|| {
                let rect = Rect::new(inner.x, inner.y + start, inner.width, end - start);
                (rect, index)
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::scroll_top;

    #[test]
    fn the_page_scrolls_only_as_far_as_the_picked_entry_needs() {
        // (was, picked, height, rows) -> top
        let cases = [
            ((0, None, 100, 20), 0),
            ((90, None, 100, 20), 80),
            ((0, Some((10, 14)), 100, 20), 0),
            ((0, Some((30, 34)), 100, 20), 14),
            ((40, Some((30, 34)), 100, 20), 30),
            // Taller than the page: its top shows.
            ((0, Some((30, 60)), 100, 20), 30),
            ((0, None, 10, 20), 0),
        ];
        for ((was, picked, height, rows), want) in cases {
            assert_eq!(
                scroll_top(was, picked, height, rows),
                want,
                "{was} {picked:?}"
            );
        }
    }
}
