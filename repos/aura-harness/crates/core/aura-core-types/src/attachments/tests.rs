use super::*;

#[test]
fn sanitize_file_name_table() {
    let long_stem = "a".repeat(150);
    let cases: Vec<(String, String)> = vec![
        ("report.pdf".into(), "report.pdf".into()),
        ("../../etc/passwd".into(), "passwd".into()),
        ("..".into(), "file".into()),
        (".".into(), "file".into()),
        ("".into(), "file".into()),
        ("dir/".into(), "file".into()),
        (r"C:\x\a.png".into(), "a.png".into()),
        ("C:a.png".into(), "C_a.png".into()),
        (".bashrc".into(), "bashrc".into()),
        ("  spaced name.txt  ".into(), "spaced name.txt".into()),
        ("trailing...".into(), "trailing".into()),
        ("tab\there\u{0}.txt".into(), "tab_here_.txt".into()),
        ("a<b>c:d\"e|f?g*h.txt".into(), "a_b_c_d_e_f_g_h.txt".into()),
        ("CON.txt".into(), "_CON.txt".into()),
        ("con".into(), "_con".into()),
        ("Com1.tar.gz".into(), "_Com1.tar.gz".into()),
        ("console.txt".into(), "console.txt".into()),
        (format!("{long_stem}.md"), format!("{}.md", "a".repeat(97))),
        ("日本語のファイル.txt".into(), "日本語のファイル.txt".into()),
    ];
    for (input, want) in cases {
        let got = sanitize_file_name(&input);
        assert_eq!(got, want, "sanitizing {input:?}");
        assert!(got.len() <= MAX_NAME_BYTES, "{got:?} is too long");
        assert!(is_sanitized(&got), "{got:?} is stable");
    }
}

#[test]
fn sanitize_cuts_multibyte_names_on_a_char_boundary() {
    // 3-byte chars: 100 is not a multiple of 3, so a byte cut would split one.
    let name = format!("{}.txt", "語".repeat(60));
    let got = sanitize_file_name(&name);
    assert!(got.len() <= MAX_NAME_BYTES);
    assert!(got.ends_with(".txt"));
    assert_eq!(got, format!("{}.txt", "語".repeat(32)));
}

#[test]
fn sanitize_drops_an_overlong_extension_when_cutting() {
    let name = format!("{}.{}", "b".repeat(10), "x".repeat(120));
    let got = sanitize_file_name(&name);
    assert_eq!(got.len(), MAX_NAME_BYTES);
    assert!(got.starts_with("bbbbbbbbbb."));
}

#[test]
fn dedupe_names_numbers_repeats_ignoring_case() {
    let names: Vec<String> = ["a.txt", "A.txt", "a.txt", "b", "b", "a (2).txt"]
        .into_iter()
        .map(String::from)
        .collect();
    assert_eq!(
        dedupe_names(&names),
        [
            "a.txt",
            "A (2).txt",
            "a (3).txt",
            "b",
            "b (2)",
            "a (2) (2).txt"
        ]
    );
}

fn file(bytes: u64) -> AttachmentSize<'static> {
    AttachmentSize {
        kind: AttachmentKind::File,
        name: "big.bin",
        bytes,
    }
}

fn image(bytes: u64) -> AttachmentSize<'static> {
    AttachmentSize {
        kind: AttachmentKind::Image,
        name: "shot.png",
        bytes,
    }
}

#[test]
fn a_file_of_any_size_passes_and_only_a_model_image_is_bounded() {
    // The user's decision: no size limit on files. 10 MiB was the limit.
    let ten_mib = 10 * 1024 * 1024;
    for bytes in [ten_mib, ten_mib + 1, 300 * 1024 * 1024, u64::MAX] {
        assert_eq!(check_limits(&[file(bytes)]), Ok(()), "{bytes} bytes");
    }
    assert_eq!(check_limits(&[image(MAX_IMAGE_BYTES)]), Ok(()));
    let err = check_limits(&[image(MAX_IMAGE_BYTES + 1)]).unwrap_err();
    assert!(matches!(err, AttachmentLimitError::ImageTooLarge { .. }));
    assert_eq!(
        err.to_string(),
        "shot.png is 3.75 MiB; the model takes an image of at most 3.75 MiB"
    );
}

#[test]
fn an_image_the_model_cannot_take_is_a_file() {
    assert_eq!(image_kind(0), AttachmentKind::Image);
    assert_eq!(image_kind(MAX_IMAGE_BYTES), AttachmentKind::Image);
    assert_eq!(image_kind(MAX_IMAGE_BYTES + 1), AttachmentKind::File);
    assert_eq!(image_kind(u64::MAX), AttachmentKind::File);
}

#[test]
fn limits_on_counts() {
    let at_limit: Vec<_> = (0..MAX_ATTACHMENTS).map(|_| file(1)).collect();
    assert_eq!(check_limits(&at_limit), Ok(()));
    let over: Vec<_> = (0..=MAX_ATTACHMENTS).map(|_| file(1)).collect();
    assert_eq!(
        check_limits(&over),
        Err(AttachmentLimitError::TooMany {
            max: MAX_ATTACHMENTS
        })
    );
    let images: Vec<_> = (0..MAX_IMAGES).map(|_| image(1)).collect();
    assert_eq!(check_limits(&images), Ok(()));
    let images: Vec<_> = (0..=MAX_IMAGES).map(|_| image(1)).collect();
    assert_eq!(
        check_limits(&images),
        Err(AttachmentLimitError::TooManyImages { max: MAX_IMAGES })
    );
}

#[test]
fn the_total_of_a_message_has_no_limit() {
    let big = 4 * 1024 * 1024 * 1024;
    let many: Vec<_> = (0..MAX_ATTACHMENTS).map(|_| file(big)).collect();
    assert_eq!(check_limits(&many), Ok(()));
    // Sizes that overflow when added are still no reason to refuse.
    assert_eq!(check_limits(&[file(u64::MAX), file(u64::MAX)]), Ok(()));
}

#[test]
fn upload_id_parsing() {
    let id = UploadId::generate(1_764_590_000_000);
    assert!(id.as_str().starts_with("1764590000000-"));
    assert_eq!(id.as_str().len(), "1764590000000-".len() + 6);
    assert_eq!(UploadId::parse(id.as_str()), Ok(id.clone()));
    for bad in ["", "..", "a/b", "ABC", "x", "1-2-3 ", &"a".repeat(41)] {
        assert!(UploadId::parse(bad).is_err(), "{bad:?} must be refused");
    }
    assert!(UploadId::parse(&"a".repeat(40)).is_ok());
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(serde_json::from_str::<UploadId>(&json).unwrap(), id);
    assert!(serde_json::from_str::<UploadId>("\"../x\"").is_err());
}

pub(crate) fn sample_ref(kind: AttachmentKind, name: &str, label: usize) -> AttachmentRef {
    AttachmentRef {
        upload_id: UploadId::parse("1764590000000-3fa2c1").unwrap(),
        name: name.to_string(),
        media_type: match kind {
            AttachmentKind::Image => "image/png".into(),
            AttachmentKind::File => "application/pdf".into(),
        },
        kind,
        bytes: 120 * 1024,
        label,
    }
}

#[test]
fn note_lists_paths_and_marks_images() {
    let refs = [
        sample_ref(AttachmentKind::File, "report.pdf", 1),
        sample_ref(AttachmentKind::Image, "shot.png", 1),
        sample_ref(AttachmentKind::File, "nochip.txt", 0),
    ];
    assert_eq!(
        attachments_note(&refs),
        "Attached files (in your workspace):\n\
         - [file 1] report.pdf, 120 KB: .aura/uploads/1764590000000-3fa2c1/report.pdf\n\
         - [image 1] shot.png, 120 KB: .aura/uploads/1764590000000-3fa2c1/shot.png (shown above)\n\
         - nochip.txt, 120 KB: .aura/uploads/1764590000000-3fa2c1/nochip.txt"
    );
    assert_eq!(attachments_note(&[]), "");
    assert_eq!(with_attachments_note("hi", &[]), "hi");
    assert!(with_attachments_note("hi", &refs).starts_with("hi\n\nAttached files"));
    assert!(with_attachments_note("", &refs).starts_with("Attached files"));
}

#[test]
fn attachment_ref_round_trips_and_skips_a_zero_label() {
    let with_label = sample_ref(AttachmentKind::Image, "a.png", 2);
    let json = serde_json::to_value(&with_label).unwrap();
    assert_eq!(json["kind"], "image");
    assert_eq!(json["label"], 2);
    assert_eq!(
        serde_json::from_value::<AttachmentRef>(json).unwrap(),
        with_label
    );
    let without = sample_ref(AttachmentKind::File, "a.txt", 0);
    let json = serde_json::to_value(&without).unwrap();
    assert!(json.get("label").is_none());
    assert_eq!(
        serde_json::from_value::<AttachmentRef>(json).unwrap(),
        without
    );
}

#[test]
fn format_size_table() {
    let cases = [
        (0, "0 B"),
        (1023, "1023 B"),
        (1024, "1 KB"),
        (120 * 1024, "120 KB"),
        (1024 * 1024 - 1, "1024 KB"),
        (1024 * 1024, "1 MiB"),
        (1024 * 1024 + 205 * 1024, "1.2 MiB"),
        (MAX_IMAGE_BYTES, "3.75 MiB"),
        (10 * 1024 * 1024, "10 MiB"),
        (300 * 1024 * 1024, "300 MiB"),
        (1024 * 1024 * 1024 - 1, "1024 MiB"),
        (1024 * 1024 * 1024, "1 GiB"),
        (5 * 1024 * 1024 * 1024 / 2, "2.5 GiB"),
    ];
    for (bytes, want) in cases {
        assert_eq!(format_size(bytes), want, "{bytes} bytes");
    }
}
