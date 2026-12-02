use super::*;

#[test]
fn default_is_night_with_borders() {
    let appearance = Appearance::default();
    assert_eq!(appearance.mode, ThemeMode::Night);
    assert!(appearance.panel_borders);
    assert!(!appearance.icon_font);
}

#[test]
fn round_trips_through_json() {
    let appearance = Appearance {
        mode: ThemeMode::Day,
        panel_borders: false,
        icon_font: true,
    };
    let text = serde_json::to_string(&appearance).unwrap();
    assert_eq!(
        text,
        r#"{"mode":"day","panel_borders":false,"icon_font":true}"#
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
        assert_eq!(appearance.panel_borders, borders, "{text}");
        assert!(
            !appearance.icon_font,
            "older files have no icon font: {text}"
        );
    }
    assert!(Appearance::parse(r#"{"icon_font":true}"#).icon_font);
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
        panel_borders: false,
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
    assert_eq!(AppearanceFile::open(Some(path)).appearance(), day);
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
