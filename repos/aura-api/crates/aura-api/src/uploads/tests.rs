use super::*;

#[test]
fn upload_ids_are_short_lowercase_hex_and_dashes() {
    for good in [
        "a",
        "0123456789abcdef-",
        &"f".repeat(40),
        "0190f3c2-7d1e-7abc",
    ] {
        assert_eq!(UploadId::parse(good).unwrap().as_str(), good);
    }
    for bad in [
        "",
        &"a".repeat(41),
        "ABC",
        "abg",
        "a b",
        "a/b",
        "..",
        "a_b",
        "é",
    ] {
        assert_eq!(UploadId::parse(bad), Err(UploadError::BadId), "{bad}");
    }
}

#[test]
fn names_are_one_plain_file_name() {
    for good in [
        "a.png",
        "a",
        "report final (2).PDF",
        "naïve résumé.txt",
        "a #%.txt",
        &"x".repeat(100),
    ] {
        assert_eq!(FileName::parse(good).unwrap().as_str(), good);
    }
    // 50 two-byte characters are 100 bytes; one more is over.
    assert!(FileName::parse(&"é".repeat(50)).is_ok());
    for (bad, why) in [
        ("", "1 to 100 bytes"),
        (&*"x".repeat(101), "1 to 100 bytes"),
        (&*"é".repeat(51), "1 to 100 bytes"),
        ("a/b", "must not hold /"),
        ("a\\b", "must not hold /"),
        ("a<b", "must not hold /"),
        ("a>b", "must not hold /"),
        ("a:b", "must not hold /"),
        ("a\"b", "must not hold /"),
        ("a|b", "must not hold /"),
        ("a?b", "must not hold /"),
        ("a*b", "must not hold /"),
        ("a\u{0}b", "control"),
        ("a\nb", "control"),
        ("a\u{7f}b", "control"),
        ("a\u{85}b", "control"),
        (".env", "start with ."),
        ("..", "start with ."),
        ("a.", "end with ."),
        ("a ", "end with ."),
    ] {
        let err = FileName::parse(bad).unwrap_err();
        assert!(matches!(err, UploadError::BadName(_)), "{bad:?}");
        assert!(err.to_string().contains(why), "{bad:?}: {err}");
    }
}

#[test]
fn content_types_name_an_image_or_a_file() {
    for (raw, kind) in [
        ("image/png", UploadType::Image(ImageFormat::Png)),
        ("IMAGE/PNG", UploadType::Image(ImageFormat::Png)),
        (
            "image/jpeg; charset=binary",
            UploadType::Image(ImageFormat::Jpeg),
        ),
        (" image/gif ", UploadType::Image(ImageFormat::Gif)),
        ("image/webp;q=1", UploadType::Image(ImageFormat::Webp)),
        ("Application/Octet-Stream", UploadType::File),
    ] {
        assert_eq!(UploadType::parse(Some(raw)), Ok(kind), "{raw}");
    }
    for bad in [
        None,
        Some(""),
        Some("text/html"),
        Some("image/svg+xml"),
        Some("image/jpg"),
        Some("image/png2"),
        Some("application/json"),
    ] {
        assert_eq!(
            UploadType::parse(bad),
            Err(UploadError::UnsupportedType),
            "{bad:?}"
        );
    }
}

#[test]
fn limits_depend_on_the_type() {
    for file_limit in [FILE_LIMIT, VERCEL_FILE_LIMIT] {
        assert_eq!(
            UploadType::Image(ImageFormat::Png).limit(file_limit),
            3_932_160
        );
        assert_eq!(UploadType::File.limit(file_limit), file_limit);
    }
    assert_eq!(
        UploadType::File.too_large(FILE_LIMIT).to_string(),
        "a file may be at most 10485760 bytes"
    );
    assert_eq!(
        UploadType::File.too_large(VERCEL_FILE_LIMIT).to_string(),
        "a file may be at most 4194304 bytes"
    );
}

#[test]
fn images_must_start_with_their_signature() {
    let png = b"\x89PNG\r\n\x1a\nrest".as_slice();
    let jpeg = [0xFF, 0xD8, 0xFF, 0xE0].as_slice();
    let gif87 = b"GIF87a...".as_slice();
    let gif89 = b"GIF89a...".as_slice();
    let webp = b"RIFF\x10\0\0\0WEBPVP8 ".as_slice();
    let image = UploadType::Image;
    for (kind, good) in [
        (image(ImageFormat::Png), png),
        (image(ImageFormat::Jpeg), jpeg),
        (image(ImageFormat::Gif), gif87),
        (image(ImageFormat::Gif), gif89),
        (image(ImageFormat::Webp), webp),
    ] {
        assert_eq!(kind.check(good), Ok(()), "{kind:?}");
        assert!(kind.check(b"<html>").is_err(), "{kind:?}");
        assert!(kind.check(b"").is_err(), "{kind:?}");
    }
    assert!(image(ImageFormat::Png).check(jpeg).is_err());
    assert!(image(ImageFormat::Gif).check(b"GIF88a").is_err());
    assert!(image(ImageFormat::Webp).check(b"RIFF\0\0\0\0WAVE").is_err());
    assert!(image(ImageFormat::Webp).check(b"RIFF\0\0\0\0WEB").is_err());
    assert_eq!(
        image(ImageFormat::Png).check(b"x").unwrap_err().to_string(),
        "the body is not a PNG image"
    );
    assert_eq!(UploadType::File.check(b"<html>"), Ok(()));
}

#[test]
fn keys_are_under_the_owners_hash() {
    let user = ZosUserId::new("zos-user-1").unwrap();
    let owner = owner(&user);
    let full = hex::encode(Sha256::digest(b"zos-user-1"));
    assert_eq!(owner, full[..32]);
    assert_eq!(owner.len(), 32);
    assert!(owner
        .bytes()
        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    let other = super::owner(&ZosUserId::new("zos-user-2").unwrap());
    assert_ne!(owner, other);

    let id = UploadId::parse("01-ab").unwrap();
    let name = FileName::parse("a b.png").unwrap();
    assert_eq!(
        key(&user, &id, &name),
        format!("uploads/{owner}/01-ab/a b.png")
    );
}
