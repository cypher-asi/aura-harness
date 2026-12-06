use super::*;
use crate::design;

fn copy(size: ButtonSize) -> Button {
    Button::new(ButtonContent::IconLabel(Icon::Copy, "Copy".into()), size)
}

#[test]
fn sizes_differ_only_in_padding() {
    assert_eq!(copy(ButtonSize::Small).text(false), " ⧉  Copy ");
    assert_eq!(copy(ButtonSize::Large).text(false), "  ⧉  Copy  ");
    let close = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small);
    assert_eq!(close.text(false), " ✕ ");
}

#[test]
fn a_hosted_button_is_as_wide_as_a_drawn_one() {
    for size in [ButtonSize::Small, ButtonSize::Large] {
        let button = copy(size);
        let hosted = button.text(true);
        assert_eq!(UnicodeWidthStr::width(hosted.as_str()), button.width());
        assert!(hosted.contains(Icon::Copy.hosted()));
    }
}

/// `button` written from column 0 of a row of its own, in its style.
fn written(button: &Button, hosted: bool) -> Buffer {
    let width = u16::try_from(button.width()).expect("a button is narrow");
    let mut buffer = Buffer::empty(ratatui::layout::Rect::new(0, 0, width, 1));
    let style = button.style(&Theme::default());
    buffer.set_string(0, 0, button.text(hosted), style);
    buffer
}

#[test]
fn an_icons_words_start_after_its_icon_column_and_the_gap() {
    let labelled = [
        (Icon::Copy, "Copy"),
        (Icon::Checkmark, "Copied"),
        (Icon::Send, "Send Now"),
        (Icon::Launch, "Open"),
    ];
    for (icon, label) in labelled {
        for size in [ButtonSize::Small, ButtonSize::Large] {
            for hosted in [false, true] {
                let button = Button::new(ButtonContent::IconLabel(icon, label.into()), size);
                let buffer = written(&button, hosted);
                let symbols: Vec<&str> = buffer.content.iter().map(Cell::symbol).collect();
                let glyph = size.padding();
                let words = glyph + ICON_COLUMNS + ICON_GAP;
                let case = format!("{icon:?} {size:?} hosted {hosted}: {symbols:?}");
                assert_eq!(symbols[glyph], icon.glyph(hosted), "{case}");
                assert!(
                    symbols[glyph + 1..words].iter().all(|s| *s == " "),
                    "{case}"
                );
                let first = label.chars().next().map(String::from);
                assert_eq!(Some(symbols[words].to_owned()), first, "{case}");
            }
        }
    }
}

#[test]
fn an_icon_and_words_light_and_mark_as_one_across_the_gap() {
    let theme = Theme::default();
    for size in [ButtonSize::Small, ButtonSize::Large] {
        let button = copy(size).with_hover(true);
        let buffer = written(&button, true);
        let lit = design::button_hover(&theme).bg;
        let want = u16::try_from(button.width()).expect("a button is narrow");
        for (column, cell) in buffer.content.iter().enumerate() {
            assert_eq!(cell.bg, lit.unwrap_or_default(), "{size:?} column {column}");
            let (width, first) = text_button_mark(cell).expect("every cell is the button's");
            assert_eq!(width, want, "{size:?} column {column}");
            assert_eq!(usize::from(first), size.padding(), "{size:?}");
        }
    }
}

#[test]
fn content_is_centred_in_its_content_width() {
    let button =
        Button::new(ButtonContent::Label("ok".into()), ButtonSize::Small).with_content_width(6);
    assert_eq!(button.text(false), "   ok   ");
    assert_eq!(button.width(), 8);
}

#[test]
fn a_button_lights_under_the_pointer_and_turns_the_accent_when_done() {
    let theme = Theme::default();
    let rest = copy(ButtonSize::Small);
    assert_eq!(rest.style(&theme).fg, Some(theme.colors.muted));
    assert_eq!(rest.style(&theme).bg, None);
    let lit = rest.clone().with_hover(true).style(&theme);
    assert_eq!(lit.bg, Some(theme.colors.surface_hover));
    assert_eq!(lit.fg, Some(theme.colors.list_primary));
    let done = rest.with_done(true).style(&theme);
    assert_eq!(done.fg, Some(theme.colors.success));
}

#[test]
fn a_square_button_is_the_small_icons_columns_drawn_or_hosted() {
    for icon in Icon::ALL {
        let button = Button::square(icon);
        assert_eq!(button.width(), ICON_COLUMNS, "{icon:?}");
        for hosted in [false, true] {
            let text = button.text(hosted);
            assert_eq!(
                UnicodeWidthStr::width(text.as_str()),
                ICON_COLUMNS,
                "{icon:?} hosted {hosted}: {text:?}"
            );
            let view = IconView::new(icon, IconSize::Small, ratatui::style::Color::Reset);
            assert_eq!(text, view.text(hosted), "{icon:?} hosted {hosted}");
        }
    }
}

#[test]
fn a_hosted_square_button_has_the_blank_cell_its_icon_is_drawn_across() {
    let text = Button::square(Icon::Home).text(true);
    assert!(text.starts_with(Icon::Home.hosted()), "{text:?}");
    assert!(text.ends_with(' '), "{text:?}");
}

#[test]
fn a_square_button_has_no_padding_where_small_and_large_do() {
    let square = Button::square(Icon::Close).text(false);
    assert!(square.starts_with(Icon::Close.glyph(false)), "{square:?}");
    assert_eq!(square, format!("{} ", Icon::Close.glyph(false)));
    for size in [ButtonSize::Small, ButtonSize::Large] {
        let padded = Button::new(ButtonContent::Icon(Icon::Close), size).text(false);
        assert!(padded.starts_with(' '), "{size:?}: {padded:?}");
    }
}

#[test]
fn a_square_label_is_centred_in_the_icon_column() {
    let initial = Button::new(ButtonContent::Label("H".into()), ButtonSize::Square);
    assert_eq!(initial.text(false), "H ");
    assert_eq!(initial.width(), ICON_COLUMNS);
}

#[test]
fn a_square_button_lights_with_the_buttons_hover_fill() {
    let theme = Theme::default();
    let rest = Button::square(Icon::Settings);
    let colors = |style: Style| (style.fg, style.bg);
    assert_eq!(
        colors(rest.style(&theme)),
        colors(design::button_text(&theme))
    );
    let lit = rest.with_hover(true).style(&theme);
    assert_eq!(colors(lit), colors(design::button_hover(&theme)));
    assert_eq!(lit.bg, Some(theme.colors.surface_hover));
}

/// The mark `button`'s style puts on a cell, decoded.
fn mark_of(button: &Button) -> Option<(u16, u16)> {
    let mut cell = Cell::default();
    cell.set_style(button.style(&Theme::default()));
    icon_button_mark(&cell)
}

#[test]
fn every_icon_button_marks_its_width_and_its_glyphs_column() {
    for icon in Icon::ALL {
        for size in [ButtonSize::Small, ButtonSize::Large, ButtonSize::Square] {
            let button = Button::new(ButtonContent::Icon(icon), size);
            let (width, offset) = mark_of(&button).expect("an icon button is marked");
            assert_eq!(usize::from(width), button.width(), "{icon:?} {size:?}");
            let text = button.text(false);
            let glyph = icon.glyph(false);
            let before: String = text.chars().take(usize::from(offset)).collect();
            assert!(before.trim().is_empty(), "{icon:?} {size:?}: {text:?}");
            let rest: String = text.chars().skip(usize::from(offset)).collect();
            assert!(rest.starts_with(glyph), "{icon:?} {size:?}: {text:?}");
        }
    }
}

#[test]
fn a_small_icon_buttons_glyph_is_after_its_padding_and_a_squares_first() {
    let close = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small);
    assert_eq!(mark_of(&close), Some((3, 1)));
    assert_eq!(mark_of(&Button::square(Icon::Home)), Some((2, 0)));
    let large = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Large);
    assert_eq!(mark_of(&large), Some((5, 2)));
}

#[test]
fn buttons_with_words_carry_no_icon_mark_and_a_lone_mark_does() {
    assert_eq!(mark_of(&copy(ButtonSize::Small)), None);
    let label = Button::new(ButtonContent::Label("Sign out".into()), ButtonSize::Small);
    assert_eq!(mark_of(&label), None);
    let check = Button::new(ButtonContent::Mark("✓", None), ButtonSize::Small);
    assert_eq!(mark_of(&check), Some((3, 1)));
    assert_eq!(text_mark_of(&check), None, "an icon-only button");
    let worded = Button::new(
        ButtonContent::Mark("✓", Some("Copied".into())),
        ButtonSize::Small,
    );
    assert_eq!(mark_of(&worded), None);
}

/// The text mark `button`'s style puts on a cell, decoded.
fn text_mark_of(button: &Button) -> Option<(u16, u16)> {
    let mut cell = Cell::default();
    cell.set_style(button.style(&Theme::default()));
    text_button_mark(&cell)
}

#[test]
fn every_text_button_marks_its_width_and_its_first_glyphs_column() {
    let label = |words: &str| ButtonContent::Label(words.into());
    let cases = [
        (label("+3 more"), ButtonSize::Small, 0, (9, 1)),
        (label("less"), ButtonSize::Small, 7, (9, 2)),
        (label("Sign out"), ButtonSize::Large, 0, (12, 2)),
        (
            ButtonContent::IconLabel(Icon::Copy, "Copy".into()),
            ButtonSize::Small,
            0,
            (9, 1),
        ),
    ];
    for (content, size, room, want) in cases {
        let button = Button::new(content, size).with_content_width(room);
        assert_eq!(text_mark_of(&button), Some(want), "{button:?}");
        assert_eq!(usize::from(want.0), button.width(), "{button:?}");
        let text = button.text(false);
        let first = text.chars().position(|c| c != ' ');
        assert_eq!(first, Some(usize::from(want.1)), "{text:?}");
        assert_eq!(mark_of(&button), None, "never an icon mark");
    }
}

#[test]
fn the_mark_leaves_the_buttons_colors_alone() {
    let theme = Theme::default();
    for hovered in [false, true] {
        let icon = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small)
            .with_hover(hovered)
            .style(&theme);
        let label = Button::new(ButtonContent::Label("x".into()), ButtonSize::Small)
            .with_hover(hovered)
            .style(&theme);
        assert_eq!((icon.fg, icon.bg), (label.fg, label.bg));
        assert_ne!(icon.underline_color, label.underline_color);
        assert!(icon.underline_color.is_some() && label.underline_color.is_some());
    }
}

#[test]
fn a_button_too_wide_to_say_carries_no_mark() {
    let wide =
        Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small).with_content_width(20);
    assert_eq!(mark_of(&wide), None);
}

#[test]
fn clearing_the_marks_leaves_plain_cells() {
    let theme = Theme::default();
    let mut buffer = Buffer::empty(ratatui::layout::Rect::new(0, 0, 16, 1));
    let button = Button::new(ButtonContent::Icon(Icon::Close), ButtonSize::Small);
    buffer.set_string(0, 0, button.text(false), button.style(&theme));
    let more = Button::new(ButtonContent::Label("+3 more".into()), ButtonSize::Small);
    buffer.set_string(4, 0, more.text(false), more.style(&theme));
    assert!(icon_button_mark(&buffer[(1, 0)]).is_some());
    assert!(text_button_mark(&buffer[(5, 0)]).is_some());
    clear_button_marks(&mut buffer);
    assert!(buffer
        .content
        .iter()
        .all(|cell| icon_button_mark(cell).is_none() && text_button_mark(cell).is_none()));
    assert_eq!(buffer[(1, 0)].symbol(), Icon::Close.glyph(false));
    assert_eq!(buffer[(1, 0)].fg, theme.colors.muted);
}

#[test]
fn the_zui_rules_give_the_design_systems_button_looks() {
    for name in ["cyber", "day", "matrix", "synthwave", "minimal"] {
        let theme = Theme::by_name(name);
        for size in [ButtonSize::Square, ButtonSize::Small, ButtonSize::Large] {
            let button = Button::new(ButtonContent::Icon(Icon::Copy), size);
            let at_rest = button.clone().style(&theme);
            let lit = button.clone().with_hover(true).style(&theme);
            let done = button.clone().with_done(true).style(&theme);
            let both = button.with_hover(true).with_done(true).style(&theme);
            let rest_want = design::button_text(&theme);
            let lit_want = design::button_hover(&theme);
            let done_want = rest_want.patch(design::button_done(&theme));
            let both_want = lit_want.patch(design::button_done(&theme));
            for (got, want) in [
                (at_rest, rest_want),
                (lit, lit_want),
                (done, done_want),
                (both, both_want),
            ] {
                assert_eq!((got.fg, got.bg), (want.fg, want.bg), "{name} {size:?}");
            }
        }
    }
}

#[test]
fn the_node_is_the_kits_button_in_its_states() {
    let square = Button::square(Icon::Copy)
        .with_hover(true)
        .node("copy", false);
    assert!(square.has_class("button") && square.has_class("icon-button"));
    assert!(square.variants.contains(&"icon"));
    assert!(square.states.contains(zui::State::Hover));
    let words = copy(ButtonSize::Large).with_done(true).node("copy", false);
    assert!(!words.has_class("icon-button") && words.variants.contains(&"large"));
    assert!(words.states.contains(zui::State::Done));
}
