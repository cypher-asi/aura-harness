use super::*;
use crate::design::terminal_text;
use crate::themes::Theme;
use ratatui::layout::Rect;
use ratatui::style::Style;

fn run(x: u16, width: u16, kind: RunKind) -> CellRun {
    CellRun {
        y: 0,
        x,
        width,
        kind,
    }
}

#[test]
fn content_runs_leave_out_leading_blanks_and_keep_trailing_ones() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 1));
    let content = Style::default().underline_color(CONTENT_MARK);
    buffer.set_string(1, 0, "  ab  ", content);
    let runs = collect(&mut buffer);
    assert_eq!(runs, [run(3, 4, RunKind::Content)]);
    assert!(buffer
        .content
        .iter()
        .all(|c| c.underline_color == Color::Reset));
}

#[test]
fn an_all_blank_content_run_is_no_run() {
    let mut buffer = Buffer::empty(Rect::new(0, 0, 4, 1));
    buffer.set_string(0, 0, "   ", Style::default().underline_color(CONTENT_MARK));
    assert!(collect(&mut buffer).is_empty());
    assert_eq!(buffer[(0, 0)].underline_color, Color::Reset);
}

#[test]
fn icon_and_shimmer_marks_become_runs_and_leave_ordinary_cells() {
    let (hi, other) = (Color::Rgb(250, 250, 250), Color::Rgb(9, 9, 9));
    let mut buffer = Buffer::empty(Rect::new(0, 0, 8, 1));
    buffer.set_string(0, 0, "●", Style::default().underline_color(ICON_MARK));
    let shimmer = Style::default().underline_color(SHIMMER_MARK);
    buffer.set_string(2, 0, "abc", shimmer.bg(hi));
    buffer.set_string(5, 0, "d", shimmer.bg(other));
    let runs = collect(&mut buffer);
    assert_eq!(
        runs,
        [
            run(0, 1, RunKind::CentredIcon),
            run(2, 3, RunKind::Shimmer { hi }),
            run(5, 1, RunKind::Shimmer { hi: other }),
        ],
        "a shimmer of another highlight is a run of its own"
    );
    for cell in &buffer.content {
        assert_eq!(
            (cell.underline_color, cell.bg),
            (Color::Reset, Color::Reset)
        );
    }
    assert!(runs[1].contains(4, 0) && !runs[1].contains(5, 0));
}

#[test]
fn terminal_marks_are_cleared_and_keep_their_gray() {
    let theme = Theme::default();
    let mut buffer = Buffer::empty(Rect::new(0, 0, 3, 1));
    buffer[(0, 0)].set_style(terminal_text(&theme, Style::default()));
    assert!(collect(&mut buffer).is_empty());
    assert_eq!(buffer[(0, 0)].underline_color, Color::Reset);
    assert_eq!(buffer[(0, 0)].fg, theme.colors.secondary, "keeps its gray");
}
