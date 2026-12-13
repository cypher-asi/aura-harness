use super::*;

#[test]
fn signatures_match_their_formats_only() {
    let riff = |form: &[u8; 4]| [&b"RIFF\0\0\0\0"[..], form].concat();
    let cases: [(&str, Vec<u8>, MediaKind); 10] = [
        ("mp4", b"\0\0\0\x18ftypisom".to_vec(), MediaKind::Video),
        ("webm", vec![0x1a, 0x45, 0xdf, 0xa3, 1], MediaKind::Video),
        ("mp3", b"ID3\x04".to_vec(), MediaKind::Audio),
        ("mp3", vec![0xff, 0xfb, 0x90], MediaKind::Audio),
        ("wav", riff(b"WAVE"), MediaKind::Audio),
        ("flac", b"fLaC".to_vec(), MediaKind::Audio),
        ("png", b"\x89PNG\r\n\x1a\n".to_vec(), MediaKind::Image),
        ("webp", riff(b"WEBP"), MediaKind::Image),
        ("jpg", vec![0xff, 0xd8, 0xff, 0xe0], MediaKind::Image),
        ("glb", b"glTF\x02".to_vec(), MediaKind::Model),
    ];
    for (extension, head, kind) in cases {
        let format = MediaFormat::from_extension(extension).unwrap();
        assert!(format.matches(&head), "{extension}");
        assert!(head.len() <= MediaFormat::SIGNATURE_BYTES);
        assert_eq!(format.kind(), kind, "{extension}");
        assert!(!format.matches(b"#!/bin/sh\n"), "{extension}");
    }
    assert!(!MediaFormat::Wav.matches(&riff(b"WEBP")));
    assert_eq!(MediaFormat::from_extension("MP4"), Some(MediaFormat::Mp4));
    assert_eq!(MediaFormat::from_extension("exe"), None);
    assert_eq!(MediaFormat::Mp4.content_type(), "video/mp4");
}

#[test]
fn a_link_round_trips_with_its_name_encoded() {
    let id = UploadId::parse("1764590000000-a1b2c3").unwrap();
    for name in ["clip.mp4", "my clip #2 (final).mp4", "naïve.png"] {
        let link = MediaLink::new(id.clone(), name).unwrap();
        let text = link.to_string();
        assert!(text.starts_with("aura-media:1764590000000-a1b2c3/"));
        assert!(!text.contains(' ') && !text.contains('#') && !text.contains('('));
        assert_eq!(MediaLink::parse(&text), Some(link), "{text}");
    }
    assert_eq!(
        MediaLink::new(id, "clip.mp4").unwrap().format(),
        Some(MediaFormat::Mp4)
    );
}

#[test]
fn a_link_that_could_leave_its_folder_is_none() {
    for url in [
        "aura-media:1764590000000-a1b2c3/..",
        "aura-media:1764590000000-a1b2c3/%2E%2E",
        "aura-media:1764590000000-a1b2c3/a%2Fb.mp4",
        "aura-media:1764590000000-a1b2c3/.hidden.mp4",
        "aura-media:../clip.mp4",
        "aura-media:NOT-HEX/clip.mp4",
        "aura-media:1764590000000-a1b2c3/",
        "aura-media:1764590000000-a1b2c3/bad%zz.mp4",
        "aura-media:1764590000000-a1b2c3/bad%+1.mp4",
        "aura-file:clip.mp4",
    ] {
        assert_eq!(MediaLink::parse(url), None, "{url}");
    }
}

#[test]
fn every_format_reads_back_from_its_extension() {
    for extension in [
        "mp4", "mov", "webm", "mkv", "m4a", "mp3", "wav", "ogg", "flac", "png", "jpg", "gif",
        "webp", "glb",
    ] {
        let format = MediaFormat::from_extension(extension).unwrap();
        assert_eq!(format.extension(), extension);
    }
}
