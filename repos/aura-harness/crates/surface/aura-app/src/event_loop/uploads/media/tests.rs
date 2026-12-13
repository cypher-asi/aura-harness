use super::*;
use aura_core_types::attachments::UploadId;

fn link(name: &str) -> MediaLink {
    MediaLink::new(UploadId::parse("1764590000000-a1b2c3").unwrap(), name).unwrap()
}

#[test]
fn fetched_media_is_cached_under_its_id_and_name() {
    let dir = Path::new("/data");
    assert_eq!(
        cache_path(dir, &link("clip.mp4")),
        Path::new("/data/media-cache/1764590000000-a1b2c3/clip.mp4")
    );
}

#[test]
fn the_link_an_agent_writes_opens_the_same_media() {
    let media = link("my clip [final].mp4");
    let written = markdown_link(&media);
    assert!(written.starts_with("[my clip final.mp4](aura-media:1764590000000-a1b2c3/"));
    let url = written
        .split_once("](")
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .unwrap();
    assert_eq!(MediaLink::parse(url), Some(media));
}

#[test]
fn the_tool_asks_for_one_workspace_path() {
    let definition = definition();
    assert_eq!(definition.name, PUBLISH_MEDIA_TOOL_NAME);
    assert_eq!(
        definition.input_schema["required"],
        serde_json::json!(["path"])
    );
}

#[test]
fn a_source_image_becomes_a_data_url_only_when_it_is_one() {
    let png = b"\x89PNG\r\n\x1a\nrest";
    let url = generate::image_data_url(png).unwrap();
    let data = url.strip_prefix("data:image/png;base64,").unwrap();
    let decoded = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, data);
    assert_eq!(decoded.unwrap(), png);
    assert!(generate::image_data_url(b"#!/bin/sh").is_err());
    let large = vec![0u8; usize::try_from(generate::MAX_SOURCE_IMAGE).unwrap() + 1];
    assert!(generate::image_data_url(&large).is_err());
}

#[test]
fn a_result_is_named_after_its_prompt_and_format() {
    use aura_core_types::media::MediaFormat;
    use aura_exec_tools::generation::{parse_args, GenerationKind};
    let args = parse_args(
        GenerationKind::Video,
        &serde_json::json!({"prompt": "Ocean waves"}),
    )
    .unwrap();
    let name = generate::result_name(&args, MediaFormat::Mp4);
    assert!(
        name.starts_with("ocean-waves-") && name.ends_with(".mp4"),
        "{name}"
    );
}

#[test]
fn incoming_files_wait_in_folders_of_their_own() {
    let dir = Path::new("/data");
    let (a, b) = (
        incoming_path(dir, "clip.mp4"),
        incoming_path(dir, "clip.mp4"),
    );
    assert_ne!(a.parent(), b.parent());
    assert!(a.starts_with("/data/media-cache/.incoming"));
    assert_eq!(a.file_name().unwrap(), "clip.mp4");
}
