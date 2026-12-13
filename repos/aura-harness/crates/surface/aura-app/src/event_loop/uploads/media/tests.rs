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
