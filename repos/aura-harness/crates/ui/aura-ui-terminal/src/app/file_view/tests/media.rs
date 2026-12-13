//! Media in the file view: detection by extension and signature, MP4
//! metadata without reading the media data, and playing it.

use super::super::media::clock;
use super::super::mp4;
use super::super::play::playable_path;
use super::*;
use crate::app::{App, DetailView};
use crossterm::event::{KeyCode, KeyModifiers};
use std::io::{Cursor, Seek, SeekFrom, Write};
use std::time::Duration;

/// One MP4 box: its 32-bit size, type and content.
fn mp4_box(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let size = u32::try_from(8 + content.len()).unwrap();
    [&size.to_be_bytes()[..], kind, content].concat()
}

/// A version 0 `mvhd` of `duration` units at `timescale` a second.
fn mvhd(timescale: u32, duration: u32) -> Vec<u8> {
    let mut content = vec![0u8; 100];
    content[12..16].copy_from_slice(&timescale.to_be_bytes());
    content[16..20].copy_from_slice(&duration.to_be_bytes());
    mp4_box(b"mvhd", &content)
}

/// A `trak` whose version 0 `tkhd` is `width` by `height`.
fn trak(width: u32, height: u32) -> Vec<u8> {
    let mut tkhd = vec![0u8; 84];
    tkhd[76..80].copy_from_slice(&(width << 16).to_be_bytes());
    tkhd[80..84].copy_from_slice(&(height << 16).to_be_bytes());
    mp4_box(b"trak", &mp4_box(b"tkhd", &tkhd))
}

/// A `moov` of an 8.2 s clip with a sound track, then a 1280x720 one.
fn moov() -> Vec<u8> {
    mp4_box(
        b"moov",
        &[mvhd(1000, 8200), trak(0, 0), trak(1280, 720)].concat(),
    )
}

fn ftyp() -> Vec<u8> {
    mp4_box(b"ftyp", b"isom\0\0\x02\0isomiso2mp41")
}

/// Write an MP4 of `mdat_bytes` of media data (sparse, never written)
/// with `moov` after it, as generated clips often are.
fn write_clip(path: &Path, mdat_bytes: u64) -> u64 {
    let mut file = fs::File::create(path).unwrap();
    file.write_all(&ftyp()).unwrap();
    let mdat_size = u32::try_from(8 + mdat_bytes).unwrap();
    file.write_all(&mdat_size.to_be_bytes()).unwrap();
    file.write_all(b"mdat").unwrap();
    file.seek(SeekFrom::Current(i64::try_from(mdat_bytes).unwrap()))
        .unwrap();
    file.write_all(&moov()).unwrap();
    file.stream_position().unwrap()
}

#[test]
fn an_8_mb_clip_opens_as_a_video_card_without_being_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.mp4");
    let size = write_clip(&path, 8_276_000);

    let view = FileView::load(&path, Some(dir.path()));
    let media = view.media().expect("a media card");
    assert_eq!(media.format, MediaFormat::Mp4);
    assert_eq!(media.kind(), MediaKind::Video);
    assert_eq!(media.bytes, size);
    assert_eq!(media.frame, Some((1280, 720)));
    assert_eq!(media.duration, Some(Duration::from_millis(8200)));
    assert_eq!(
        media.summary(),
        "Video \u{b7} MP4 \u{b7} 1280\u{d7}720 \u{b7} 0:08 \u{b7} 7.89 MiB"
    );
    assert!(view.body.lines().is_empty());
    assert_eq!(view.cut_from, None);
}

#[test]
fn a_clip_of_hundreds_of_megabytes_still_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("long.mov");
    write_clip(&path, 300 * 1024 * 1024);
    let view = FileView::load(&path, None);
    assert_eq!(view.media().map(|m| m.format), Some(MediaFormat::QuickTime));
}

#[test]
fn a_media_name_on_other_bytes_is_not_media() {
    let dir = tempfile::tempdir().unwrap();
    let text = dir.path().join("notes.mp4");
    fs::write(&text, "not a video\n").unwrap();
    assert_eq!(
        FileView::load(&text, None).body,
        FileBody::Text("not a video\n".into())
    );
    let program = dir.path().join("run.png");
    fs::write(&program, b"\x7fELF\x02\x01\x01\0\0\0").unwrap();
    assert!(matches!(
        FileView::load(&program, None).body,
        FileBody::Note(_)
    ));
}

#[test]
fn signatures_match_their_formats_only() {
    let riff = |form: &[u8; 4]| [&b"RIFF\0\0\0\0"[..], form].concat();
    let cases: [(&str, Vec<u8>, MediaKind); 9] = [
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
        assert_eq!(format.kind(), kind, "{extension}");
        assert!(!format.matches(b"#!/bin/sh\n"), "{extension}");
    }
    assert!(!MediaFormat::Wav.matches(&riff(b"WEBP")));
    assert_eq!(MediaFormat::from_extension("MP4"), Some(MediaFormat::Mp4));
    assert_eq!(MediaFormat::from_extension("rs"), None);
}

#[test]
fn an_image_card_gives_its_size_in_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shot.png");
    image::RgbImage::new(40, 30).save(&path).unwrap();
    let view = FileView::load(&path, None);
    let media = view.media().expect("an image card");
    assert_eq!(
        (media.kind(), media.frame),
        (MediaKind::Image, Some((40, 30)))
    );
}

#[test]
fn moov_is_found_before_or_after_the_media_data() {
    let first = [ftyp(), moov(), mp4_box(b"mdat", &[0; 32])].concat();
    let last = [ftyp(), mp4_box(b"mdat", &[0; 32]), moov()].concat();
    for bytes in [first, last] {
        let len = bytes.len() as u64;
        let info = mp4::probe(&mut Cursor::new(bytes), len).expect("moov");
        assert_eq!(info.frame, Some((1280, 720)));
        assert_eq!(info.duration, Some(Duration::from_millis(8200)));
    }
}

#[test]
fn a_64_bit_media_data_box_is_skipped() {
    let mut large = vec![0, 0, 0, 1];
    large.extend_from_slice(b"mdat");
    large.extend_from_slice(&(16u64 + 4).to_be_bytes());
    large.extend_from_slice(&[0; 4]);
    let bytes = [ftyp(), large, moov()].concat();
    let len = bytes.len() as u64;
    let info = mp4::probe(&mut Cursor::new(bytes), len).expect("moov");
    assert_eq!(info.frame, Some((1280, 720)));
}

#[test]
fn malformed_boxes_give_nothing_rather_than_panic() {
    let cases: [Vec<u8>; 4] = [
        Vec::new(),
        ftyp()[..10].to_vec(),
        // A box claiming more than the file holds
        [ftyp(), vec![0xff, 0xff, 0xff, 0xff], b"mdat".to_vec()].concat(),
        // A box claiming less than its own header
        [ftyp(), vec![0, 0, 0, 3], b"moov".to_vec()].concat(),
    ];
    for bytes in cases {
        let len = bytes.len() as u64;
        assert_eq!(mp4::probe(&mut Cursor::new(bytes), len), None);
    }
    // A moov whose children are cut short still gives what it can.
    let cut = mp4_box(b"moov", &[mvhd(600, 1200), vec![0, 0, 0, 200]].concat());
    let bytes = [ftyp(), cut].concat();
    let len = bytes.len() as u64;
    let info = mp4::probe(&mut Cursor::new(bytes), len).expect("moov");
    assert_eq!(info.duration, Some(Duration::from_secs(2)));
    assert_eq!(info.frame, None);
}

#[test]
fn clocks_read_as_a_player_shows_them() {
    for (millis, shown) in [
        (0, "0:00"),
        (8_200, "0:08"),
        (8_600, "0:09"),
        (754_000, "12:34"),
        (3_723_000, "1:02:03"),
    ] {
        assert_eq!(clock(Duration::from_millis(millis)), shown);
    }
}

#[test]
fn media_on_a_cloud_machine_is_not_read_as_text() {
    let view = FileView::remote_media(Path::new("out/clip.mp4"), None).expect("media");
    assert!(matches!(&view.body, FileBody::Note(note) if note.starts_with("Video on")));
    assert!(FileView::remote_media(Path::new("src/main.rs"), None).is_none());
}

#[test]
fn enter_hands_an_open_clip_to_the_system_player() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.mp4");
    write_clip(&path, 1024);
    let mut app = App::new();
    app.open_detail(DetailView::File(Box::new(FileView::load(&path, None))));

    app.handle_key(crossterm::event::KeyEvent::new(
        KeyCode::Enter,
        KeyModifiers::empty(),
    ));
    let opened = fs::canonicalize(&path).unwrap().display().to_string();
    assert_eq!(app.opened_links(), [opened]);
    assert!(
        matches!(app.detail_view(), Some(DetailView::File(_))),
        "stays open"
    );
}

#[test]
fn only_media_with_a_safe_path_reaches_the_opener() {
    let dir = tempfile::tempdir().unwrap();
    let clip = dir.path().join("a&b.mp4");
    write_clip(&clip, 16);
    assert!(playable_path(&clip, false).is_ok());
    assert!(playable_path(&clip, true).is_err(), "cmd reads &");

    let swapped = dir.path().join("swapped.mp4");
    fs::write(&swapped, "#!/bin/sh\n").unwrap();
    assert!(playable_path(&swapped, false).is_err());
    assert!(playable_path(&dir.path().join("gone.mp4"), false).is_err());
}
