use super::*;

fn media(bytes: u64, content_type: &str, sha256: &str) -> NewMedia {
    NewMedia {
        bytes,
        content_type: content_type.to_string(),
        sha256: sha256.to_string(),
    }
}

const SHA: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

#[test]
fn a_manifest_counts_its_parts_from_its_bytes() {
    let part = PART_BYTES as u64;
    for (bytes, parts) in [
        (1, 1),
        (part, 1),
        (part + 1, 2),
        (8_276_708, 2),
        (MEDIA_LIMIT, MAX_PARTS),
    ] {
        let manifest = Manifest::new(media(bytes, "Video/MP4", SHA)).unwrap();
        assert_eq!(manifest.parts, parts, "{bytes}");
        assert_eq!(manifest.part_bytes, part);
        assert_eq!(manifest.content_type, "video/mp4");
    }
}

#[test]
fn a_manifest_is_refused_for_what_it_breaks() {
    let cases = [
        (media(0, "video/mp4", SHA), "BadManifest"),
        (media(MEDIA_LIMIT + 1, "video/mp4", SHA), "TooLarge"),
        (
            media(10, "application/octet-stream", SHA),
            "UnsupportedType",
        ),
        (media(10, "text/html", SHA), "UnsupportedType"),
        (media(10, "video/mp4", &SHA.to_uppercase()), "BadManifest"),
        (media(10, "video/mp4", &SHA[1..]), "BadManifest"),
    ];
    for (new, why) in cases {
        let error = Manifest::new(new).unwrap_err();
        assert!(format!("{error:?}").starts_with(why), "{error:?}");
    }
}

#[test]
fn part_numbers_are_plain_and_in_range() {
    for (raw, part) in [("0", 0), ("7", 7), ("63", 63)] {
        assert_eq!(part_number(raw), Ok(part));
    }
    for bad in ["", "64", "-1", "01", "1.0", "a", "100", " 1", "+1"] {
        assert_eq!(part_number(bad), Err(MediaError::BadPart), "{bad}");
    }
}

#[test]
fn keys_sit_under_the_users_owner() {
    let user = ZosUserId::new("zos-user-1").unwrap();
    let id = UploadId::parse("1764590000000-a1b2c3").unwrap();
    let name = FileName::parse("clip.mp4").unwrap();
    let owner = owner(&user);
    assert_eq!(
        manifest_key(&user, &id, &name),
        format!("media/{owner}/1764590000000-a1b2c3/clip.mp4/manifest.json")
    );
    assert_eq!(
        part_key(&user, &id, &name, 3),
        format!("media/{owner}/1764590000000-a1b2c3/clip.mp4/3")
    );
}
