use super::*;

#[test]
fn test_slash_menu_spans_chat_width_above_input() {
    let mut app = app_with_model(None);
    type_text(&mut app, "/log");
    let rows = render_rows(&mut app, 120);
    let n = rows.len();

    let (_, chat_left, chat_right) = chat_panel(&rows);

    let menu_bottom = &rows[n - 4];
    let chars: Vec<char> = menu_bottom.chars().collect();
    assert_eq!(chars[chat_left], '└', "{menu_bottom:?}");
    assert_eq!(chars[chat_right], '┘', "{menu_bottom:?}");
    assert!(menu_bottom.contains("Esc close"), "{menu_bottom:?}");

    assert!(rows[n - 7].contains("› /log "), "{:?}", rows[n - 7]);
    assert!(rows[n - 6].contains("  /login"), "{:?}", rows[n - 6]);
    assert!(rows[n - 6].contains("Login for cloud models"));
    assert!(rows[n - 5].contains("  /logout"), "{:?}", rows[n - 5]);
    assert!(rows[n - 8].contains(" COMMANDS "), "{:?}", rows[n - 8]);
    let menu_top: Vec<char> = rows[n - 8].chars().collect();
    assert_eq!(menu_top[chat_left], '┌');
    assert_eq!(menu_top[chat_right], '┐');

    type_text(&mut app, " ");
    let rows = render_rows(&mut app, 120);
    assert!(!rows.join("\n").contains(" COMMANDS "));
}

#[test]
fn test_slash_menu_reads_a_command_then_its_description_in_two_tiers() {
    let mut app = app_with_model(None);
    type_text(&mut app, "/log");
    let buffer = render_buffer(&mut app, 120);
    let colors = test_theme().colors;
    let fg = |row: &str, needle: &str| {
        find_cell(&buffer, row_of(&buffer, row), needle).and_then(|(_, style)| style.fg)
    };
    assert_eq!(fg("  /login", "/login"), Some(colors.list_primary));
    assert_eq!(
        fg("  /login", "Login for cloud models"),
        Some(colors.list_secondary)
    );
    assert_eq!(
        fg("› /log ", "/log "),
        Some(colors.on_selection),
        "the highlighted row stays white"
    );
}

#[test]
fn test_mention_picker_lists_files_above_the_input() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("src")).unwrap();
    std::fs::write(dir.path().join("src/main.rs"), "").unwrap();
    let mut app = app_with_model(None);
    app.process_command(crate::events::UiCommand::SetSandboxRoot(
        dir.path().to_path_buf(),
    ));
    type_text(&mut app, "look at @ma");
    let rows = render_rows(&mut app, 120);
    let n = rows.len();
    assert!(rows[n - 6].contains(" FILES "), "{:?}", rows[n - 6]);
    assert!(rows[n - 5].contains("› @src/main.rs"), "{:?}", rows[n - 5]);
    assert!(rows[n - 4].contains("Enter insert"), "{:?}", rows[n - 4]);

    type_text(&mut app, " ");
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(!screen.contains(" FILES "));
}

#[test]
fn test_input_shows_image_chips_and_pasted_newlines() {
    let theme = test_theme();
    let mut app = app_with_model(None);
    app.handle_paste("first\nsecond");
    app.attach_image(b"\x89PNG\r\n\x1a\nimage").unwrap();
    let rows = render_rows(&mut app, 120);
    let input_row = &rows[rows.len() - INPUT_FROM_BOTTOM];
    let first_row = &rows[rows.len() - INPUT_FROM_BOTTOM - 1];
    assert!(input_row.contains("│    second [image 1]"), "{input_row:?}");
    assert!(first_row.contains("│ +  first "), "{first_row:?}");
    assert!(!first_row.contains('↵') && !input_row.contains('↵'));

    let picked = |live: &[String]| {
        let spans =
            super::super::input::prose_spans("see @src/a.rs and [image 2] me@x", &theme, live);
        (spans.iter())
            .filter(|s| s.style.add_modifier.contains(Modifier::UNDERLINED))
            .map(|s| (s.content.to_string(), s.style.fg))
            .collect::<Vec<_>>()
    };
    let (mention, accent) = (Some(theme.colors.foreground), Some(theme.colors.success));
    assert_eq!(
        picked(&["[image 2]".to_string()]),
        [
            ("@src/a.rs".to_string(), mention),
            ("[image 2]".to_string(), accent)
        ]
    );
    assert_eq!(
        picked(&[]),
        [("@src/a.rs".to_string(), mention)],
        "a chip with no image under it is text"
    );

    submit(&mut app, "");
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(screen.contains("[image 1]"), "the chat shows the chip");
}

#[test]
fn test_help_lists_the_input_keys_without_clipping() {
    let mut app = crate::App::new();
    submit(&mut app, "/help");
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 50)).unwrap();
    terminal
        .draw(|frame| super::super::render(frame, &mut app, &test_theme()))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let screen: String = (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
                + "\n"
        })
        .collect();
    for (keys, what) in [
        ("@path", "Attach a file or folder"),
        ("Ctrl+V", "Paste an image (or text)"),
        ("Ctrl+G", "Edit the input in $EDITOR"),
    ] {
        let line = format!("{keys:<24}{what}");
        assert!(screen.contains(&line), "{line:?} missing:\n{screen}");
    }
    assert!(!screen.contains("Press any key"), "no key hints:\n{screen}");
}

#[test]
fn test_agent_space_shows_permanent_agents_to_add() {
    use crate::events::{AgentDefinitionSummary, UiCommand};

    let mut app = app_with_model(None);
    app.process_command(UiCommand::SetAgentDefinitions(vec![
        AgentDefinitionSummary {
            name: "explorer".to_string(),
            description: "Reads code\nand more".to_string(),
            ..Default::default()
        },
        AgentDefinitionSummary {
            name: "reviewer".to_string(),
            description: "Reviews diffs".to_string(),
            ..Default::default()
        },
    ]));
    type_text(&mut app, "/agent ");
    let rows = render_rows(&mut app, 120);
    let n = rows.len();

    assert!(
        rows[n - 7].contains(" ADD AGENT TO PROJECT "),
        "{:?}",
        rows[n - 7]
    );
    assert!(
        rows[n - 6].contains("› explorer   Reads code"),
        "{:?}",
        rows[n - 6]
    );
    assert!(!rows[n - 6].contains("and more"));
    assert!(
        rows[n - 5].contains("  reviewer   Reviews diffs"),
        "{:?}",
        rows[n - 5]
    );
    assert!(rows[n - 4].contains("Enter add"), "{:?}", rows[n - 4]);
}

#[test]
fn test_footer_shows_model_thinking_and_local_slug_and_the_header_holds_none() {
    let rows = render_with_user(None, 120);
    let header = rows[0].trim();
    assert!(header.starts_with("AURA CLI"), "{header:?}");
    assert!(header.ends_with('☰'), "{header:?}");
    for gone in ["qwen3:4b", "auto", "LO", "●"] {
        assert!(!header.contains(gone), "{gone} in {header:?}");
    }
    let footer = &rows[rows.len() - 1];
    assert!(footer.contains("qwen3:4b · auto · LO"), "{footer:?}");

    let n = rows.len();
    let (_, chat_left, chat_right) = chat_panel(&rows);
    let divider: Vec<char> = rows[n - 4].chars().collect();
    let box_bottom: Vec<char> = rows[n - 2].chars().collect();
    assert_eq!((divider[chat_left], divider[chat_right]), ('├', '┤'));
    assert_eq!((box_bottom[chat_left], box_bottom[chat_right]), ('└', '┘'));
    let above: Vec<char> = rows[n - 5].chars().collect();
    assert_eq!(
        (above[chat_left], above[chat_right]),
        ('│', '│'),
        "the chat panel runs down to the line above the input: {:?}",
        rows[n - 5]
    );

    let input_row = &rows[n - INPUT_FROM_BOTTOM];
    assert!(input_row.contains("│ +  Ask anything"), "{input_row:?}");
    assert!(!input_row.contains("]$ "), "{input_row:?}");
    assert!(!input_row.contains("qwen3:4b"), "{input_row:?}");

    let footer: String = rows[n - 1]
        .chars()
        .skip(chat_left)
        .take(chat_right - chat_left)
        .collect();
    assert!(footer.trim_start().starts_with("qwen3:4b"), "{footer:?}");
    assert!(footer.contains("● Ready"), "{footer:?}");
    assert!(
        footer.trim_end().ends_with("💻  local"),
        "the placement switch ends the footer: {footer:?}"
    );
    assert!(!footer.contains("/model"));
}

#[test]
fn test_the_plus_is_drawn_and_attached_files_show_with_a_remove_button() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("report.pdf");
    std::fs::write(&path, b"%PDF").unwrap();
    let mut app = app_with_model(None);
    let rows = render_rows(&mut app, 120);
    assert!(
        rows[rows.len() - INPUT_FROM_BOTTOM].contains("\u{2502} +  Ask anything"),
        "the + sits where the prompt starts"
    );
    assert!(app.input_attach_area().is_some(), "and can be clicked");

    app.attach_path(&path).unwrap();
    let screen = render_rows(&mut app, 120).join("\n");
    assert!(screen.contains(" ATTACHED "), "{screen}");
    assert!(
        screen.contains("[file 1] report.pdf \u{b7} 4 B  \u{2715}"),
        "{screen}"
    );
}

/// The ATTACHED strip's box is recorded for a front end that slides it:
/// from the frame an image is attached on, until it is removed, and not
/// while a view over the chat hides it.
#[test]
fn test_the_attached_strips_box_is_recorded_while_it_is_drawn() {
    let mut app = app_with_model(None);
    render_rows(&mut app, 120);
    assert_eq!(app.attached_strip(), None, "nothing attached");

    let png = crate::app::images::viewer_tests::png(40, 30);
    app.attach_image(&png).unwrap();
    let rows = render_rows(&mut app, 120);
    let strip = app.attached_strip().expect("the strip is drawn");
    let top: Vec<char> = rows[usize::from(strip.y)].chars().collect();
    let right = usize::from(strip.right() - 1);
    assert_eq!(top[usize::from(strip.x)], '\u{250c}', "{top:?}");
    assert_eq!(top[right], '\u{2510}', "{top:?}");
    assert!(rows[usize::from(strip.y)].contains(" ATTACHED "));
    // Its bottom border is the input box's rule, over the box.
    let bottom: Vec<char> = rows[usize::from(strip.bottom() - 1)].chars().collect();
    assert_eq!(bottom[usize::from(strip.x)], '\u{251c}', "{bottom:?}");
    assert_eq!(bottom[right], '\u{2524}', "{bottom:?}");
    assert_eq!(
        app.input_slot().and_then(|slot| slot.rule),
        Some(strip.bottom() - 1)
    );

    app.open_detail(crate::app::DetailView::Record);
    render_rows(&mut app, 120);
    assert_eq!(app.attached_strip(), None, "hidden under the view");
    app.close_detail();
    render_rows(&mut app, 120);
    assert_eq!(app.attached_strip(), Some(strip), "back as it was");

    assert!(app.remove_attachment(crate::events::AttachmentKind::Image, 1));
    render_rows(&mut app, 120);
    assert_eq!(app.attached_strip(), None, "gone with the image");
}

#[test]
fn a_picked_channel_is_a_chip_and_an_unpicked_hash_is_text() {
    let theme = test_theme();
    let chips = |live: &[String]| {
        let spans = super::super::input::prose_spans("in #zode, #ops and #123", &theme, live);
        (spans.iter())
            .filter(|s| s.style.add_modifier.contains(Modifier::UNDERLINED))
            .map(|s| s.content.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(chips(&["#zode".to_string()]), ["#zode"], "its comma is not");
    assert!(chips(&[]).is_empty(), "never picked, plain text");
}
