use super::testing::zip_bytes;
use super::*;

fn limits() -> TransferLimits {
    TransferLimits::default()
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_cycles_zip_needs_a_top_level_blend_and_the_renderer_is_inferred() {
    let dir = tempfile::tempdir().unwrap();
    for zip64 in [false, true] {
        let zip = zip_bytes(
            &[("shot.blend", b"BLENDER"), ("tex/wood.png", b"png")],
            zip64,
        );
        let path = write(dir.path(), "shot.zip", &zip);
        let archive = inspect(&path, None, &limits()).unwrap();
        assert_eq!(archive.renderer, Renderer::Cycles, "zip64: {zip64}");
        assert_eq!(archive.kind, ArchiveKind::Zip);
        assert_eq!(archive.size, zip.len() as u64);
        assert!(inspect(&path, Some(Renderer::Cycles), &limits()).is_ok());
    }
}

#[test]
fn a_scene_file_in_a_folder_or_the_wrong_renderer_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let nested = write(
        dir.path(),
        "nested.zip",
        &zip_bytes(&[("project/shot.blend", b"x")], false),
    );
    let why = inspect(&nested, None, &limits()).unwrap_err();
    assert!(
        why.contains("no .blend, .orbx or .c4d at its top level"),
        "{why}"
    );
    let why = inspect(&nested, Some(Renderer::Cycles), &limits()).unwrap_err();
    assert!(why.contains("must hold a .blend at its top level"), "{why}");

    let c4d = write(
        dir.path(),
        "c4d.zip",
        &zip_bytes(&[("shot.c4d", b"x")], false),
    );
    assert_eq!(
        inspect(&c4d, None, &limits()).unwrap().renderer,
        Renderer::Redshift
    );
    assert!(inspect(&c4d, Some(Renderer::Cycles), &limits()).is_err());

    let both = write(
        dir.path(),
        "both.zip",
        &zip_bytes(&[("a.blend", b"x"), ("b.c4d", b"x")], false),
    );
    assert!(inspect(&both, None, &limits())
        .unwrap_err()
        .contains("several"));
}

#[test]
fn an_orbx_is_octane_and_must_not_be_empty() {
    let dir = tempfile::tempdir().unwrap();
    let orbx = write(dir.path(), "scene.ORBX", b"orbx-bytes");
    let archive = inspect(&orbx, None, &limits()).unwrap();
    assert_eq!(
        (archive.kind, archive.renderer),
        (ArchiveKind::Orbx, Renderer::Octane)
    );
    assert!(inspect(&orbx, Some(Renderer::Redshift), &limits()).is_err());
    let empty = write(dir.path(), "empty.orbx", b"");
    assert!(inspect(&empty, None, &limits())
        .unwrap_err()
        .contains("empty"));
}

#[test]
fn other_files_garbage_and_oversized_archives_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let blend = write(dir.path(), "shot.blend", b"BLENDER");
    assert!(inspect(&blend, None, &limits())
        .unwrap_err()
        .contains(".zip or an .orbx"));
    let garbage = write(dir.path(), "junk.zip", &[7u8; 4096]);
    assert!(inspect(&garbage, None, &limits())
        .unwrap_err()
        .contains("readable ZIP"));

    let zip = write(
        dir.path(),
        "big.zip",
        &zip_bytes(&[("a.blend", &[0u8; 2000])], false),
    );
    let tiny = TransferLimits {
        max_upload_bytes: 1000,
        max_download_bytes: 1,
    };
    let why = inspect(&zip, None, &tiny).unwrap_err();
    assert!(why.contains("max_upload_gb"), "{why}");
}

#[test]
fn a_truncated_directory_is_not_read_past_its_end() {
    let dir = tempfile::tempdir().unwrap();
    let mut zip = zip_bytes(&[("a.blend", b"x")], false);
    // Claim 500 entries in a directory that holds one.
    let at = zip.len() - 22 + 10;
    zip[at..at + 2].copy_from_slice(&500u16.to_le_bytes());
    let path = write(dir.path(), "lying.zip", &zip);
    assert!(inspect(&path, None, &limits())
        .unwrap_err()
        .contains("readable ZIP"));
}
