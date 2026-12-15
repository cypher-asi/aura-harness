use super::*;

/// The left and kernel panels on, the main and side panels off.
const MIXED: PanelBorders = PanelBorders {
    left: true,
    main: false,
    kernel: true,
    side: false,
};

#[test]
fn default_is_night_with_every_border() {
    let appearance = Appearance::default();
    assert_eq!(appearance.mode, ThemeMode::Night);
    assert_eq!(appearance.borders, PanelBorders::all(true));
    assert!(appearance.borders.all_on());
    assert_eq!(appearance.tab_style, TabStyle::Full);
    assert!(!appearance.icon_font);
}

#[test]
fn round_trips_through_json_with_the_old_flag_beside() {
    let appearance = Appearance {
        mode: ThemeMode::Day,
        borders: MIXED,
        tab_style: TabStyle::Bottom,
        icon_font: true,
    };
    let text = serde_json::to_string(&appearance).unwrap();
    assert_eq!(
        text,
        concat!(
            r#"{"mode":"day","panel_borders":false,"icon_font":true,"#,
            r#""borders":{"left":true,"main":false,"kernel":true,"side":false},"#,
            r#""tab_style":"bottom"}"#
        ),
        "the old flag is the main panel's"
    );
    assert_eq!(Appearance::parse(&text), appearance);
}

#[test]
fn reads_aliases_and_missing_or_unknown_fields() {
    let cases = [
        (r#"{"mode":"light"}"#, ThemeMode::Day, true),
        (
            r#"{"mode":"dark","panel_borders":false}"#,
            ThemeMode::Night,
            false,
        ),
        (
            r#"{"panel_borders":false,"accent":"red"}"#,
            ThemeMode::Night,
            false,
        ),
        ("{}", ThemeMode::Night, true),
        ("not json", ThemeMode::Night, true),
        (r#"{"mode":"sepia"}"#, ThemeMode::Night, true),
    ];
    for (text, mode, borders) in cases {
        let appearance = Appearance::parse(text);
        assert_eq!(appearance.mode, mode, "{text}");
        assert_eq!(
            appearance.borders,
            PanelBorders::all(borders),
            "the old flag sets every panel: {text}"
        );
        assert!(
            !appearance.icon_font,
            "older files have no icon font: {text}"
        );
    }
    assert!(Appearance::parse(r#"{"icon_font":true}"#).icon_font);
}

#[test]
fn per_panel_borders_win_over_the_old_flag_and_missing_panels_are_on() {
    let text = r#"{"panel_borders":true,"borders":{"main":false,"side":false}}"#;
    assert_eq!(Appearance::parse(text).borders, MIXED);
    let text = r#"{"panel_borders":false,"borders":{}}"#;
    assert_eq!(Appearance::parse(text).borders, PanelBorders::all(true));
}

#[test]
fn each_panel_is_set_on_its_own() {
    for panel in BorderPanel::ALL {
        let off = PanelBorders::default().with(panel, false);
        assert!(!off.of(panel), "{panel:?}");
        assert!(!off.all_on(), "{panel:?}");
        for other in BorderPanel::ALL.into_iter().filter(|&p| p != panel) {
            assert!(off.of(other), "{panel:?} left {other:?} alone");
        }
        assert_eq!(off.with(panel, true), PanelBorders::default());
    }
    let labels: Vec<&str> = BorderPanel::ALL.iter().map(|p| p.label()).collect();
    assert_eq!(
        labels,
        ["Left panel", "Main panel", "Kernel panel", "Side panel"]
    );
}

#[test]
fn mode_names_parse_ignoring_case() {
    assert_eq!(ThemeMode::from_name("Day"), Some(ThemeMode::Day));
    assert_eq!(ThemeMode::from_name(" LIGHT "), Some(ThemeMode::Day));
    assert_eq!(ThemeMode::from_name("night"), Some(ThemeMode::Night));
    assert_eq!(ThemeMode::from_name("dark"), Some(ThemeMode::Night));
    assert_eq!(ThemeMode::from_name("cyber"), None);
    assert_eq!(ThemeMode::Day.toggled(), ThemeMode::Night);
    assert_eq!(ThemeMode::Night.toggled().name(), "day");
}

#[test]
fn missing_and_oversized_files_read_as_default() {
    let dir = tempfile::tempdir().unwrap();
    let missing = dir.path().join("none.json");
    assert_eq!(Appearance::load(&missing), Appearance::default());

    let big = dir.path().join("big.json");
    let padding = " ".repeat(usize::try_from(MAX_FILE_BYTES).unwrap() + 1);
    std::fs::write(&big, format!(r#"{{"mode":"day"}}{padding}"#)).unwrap();
    assert_eq!(Appearance::load(&big), Appearance::default());
}

#[test]
fn saves_into_a_new_folder_and_loads_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = Appearance::file_in(&dir.path().join("home"));
    let appearance = Appearance {
        mode: ThemeMode::Day,
        borders: MIXED,
        tab_style: TabStyle::Borderless,
        icon_font: false,
    };
    appearance.save(&path).unwrap();
    assert_eq!(Appearance::load(&path), appearance);
    assert!(
        !path.with_extension("json.tmp").exists(),
        "temp file renamed"
    );
}

#[test]
fn keep_writes_only_on_a_change() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(APPEARANCE_FILE);
    let mut file = AppearanceFile::open(Some(path.clone()));
    assert_eq!(file.appearance(), Appearance::default());

    file.keep(Appearance::default()).unwrap();
    assert!(!path.exists(), "nothing changed, nothing written");

    let day = Appearance {
        mode: ThemeMode::Day,
        ..Appearance::default()
    };
    file.keep(day).unwrap();
    assert_eq!(Appearance::load(&path), day);
    assert_eq!(AppearanceFile::open(Some(path.clone())).appearance(), day);

    let one_off = Appearance {
        borders: PanelBorders::default().with(BorderPanel::Kernel, false),
        ..day
    };
    file.keep(one_off).unwrap();
    assert_eq!(AppearanceFile::open(Some(path)).appearance(), one_off);
}

#[test]
fn a_file_without_a_path_keeps_in_memory_only() {
    let mut file = AppearanceFile::open(None);
    let day = Appearance {
        mode: ThemeMode::Day,
        ..Appearance::default()
    };
    file.keep(day).unwrap();
    assert_eq!(file.appearance(), day);
    assert_eq!(file.path(), None);
}

#[test]
fn a_failed_write_is_not_retried_until_the_next_change() {
    let dir = tempfile::tempdir().unwrap();
    // A file where the folder should be: the save can't make it.
    let blocker = dir.path().join("blocker");
    std::fs::write(&blocker, "").unwrap();
    let mut file = AppearanceFile::open(Some(blocker.join(APPEARANCE_FILE)));
    let day = Appearance {
        mode: ThemeMode::Day,
        ..Appearance::default()
    };
    assert!(file.keep(day).is_err());
    assert!(
        file.keep(day).is_ok(),
        "the same choice is not written again"
    );
}

#[test]
fn tab_styles_read_back_and_a_missing_or_unknown_one_is_full() {
    let cases = [
        (r#"{"tab_style":"full"}"#, TabStyle::Full),
        (r#"{"tab_style":"bottom"}"#, TabStyle::Bottom),
        (r#"{"tab_style":"none"}"#, TabStyle::Borderless),
        (r#"{"mode":"day"}"#, TabStyle::Full),
    ];
    for (text, style) in cases {
        assert_eq!(Appearance::parse(text).tab_style, style, "{text}");
    }
    let newer = Appearance::parse(r#"{"mode":"day","tab_style":"pill","icon_font":true}"#);
    assert_eq!(
        newer.tab_style,
        TabStyle::Full,
        "a newer style reads as full"
    );
    assert_eq!(newer.mode, ThemeMode::Day, "and keeps the rest of the file");
    assert!(newer.icon_font);
}

#[test]
fn tab_styles_step_through_all_three_both_ways() {
    let mut style = TabStyle::Full;
    let mut seen = Vec::new();
    for _ in TabStyle::ALL {
        seen.push(style);
        assert_eq!(style.next().previous(), style);
        style = style.next();
    }
    assert_eq!(seen, TabStyle::ALL);
    assert_eq!(style, TabStyle::Full, "back to the first");
    let labels: Vec<&str> = TabStyle::ALL.iter().map(|s| s.label()).collect();
    assert_eq!(labels, ["Full", "Bottom border", "None"]);
}
