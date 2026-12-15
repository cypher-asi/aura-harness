use super::*;
use std::sync::Mutex;

/// A file served from memory in parts of `part` bytes; `grow_at` makes
/// it report a bigger size from that offset on, as a file still written.
struct Memory {
    bytes: Vec<u8>,
    part: usize,
    grow_at: Option<u64>,
    asked: Mutex<Vec<u64>>,
}

impl Memory {
    fn new(bytes: Vec<u8>, part: usize) -> Self {
        Self {
            bytes,
            part,
            grow_at: None,
            asked: Mutex::default(),
        }
    }
}

#[async_trait]
impl PartSource for Memory {
    async fn part(&self, offset: u64) -> Result<FilePart, String> {
        self.asked.lock().unwrap().push(offset);
        let at = usize::try_from(offset).unwrap().min(self.bytes.len());
        let end = (at + self.part).min(self.bytes.len());
        let grown = self.grow_at.is_some_and(|from| offset >= from);
        Ok(FilePart {
            bytes: self.bytes[at..end].to_vec(),
            file_size: self.bytes.len() as u64 + u64::from(grown),
        })
    }
}

#[tokio::test]
async fn a_file_is_copied_part_by_part() {
    let bytes: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let source = Memory::new(bytes.clone(), 300);
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("in").join("clip.mp4");

    let size = copy_parts(&source, "clip.mp4", &dest, 10_000)
        .await
        .unwrap();

    assert_eq!(size, 1000);
    assert_eq!(std::fs::read(&dest).unwrap(), bytes);
    assert_eq!(*source.asked.lock().unwrap(), [0, 300, 600, 900]);
}

#[tokio::test]
async fn an_empty_large_or_changing_file_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("clip.mp4");

    let empty = Memory::new(Vec::new(), 10);
    let why = copy_parts(&empty, "a.mp4", &dest, 100).await.unwrap_err();
    assert!(why.contains("empty"), "{why}");

    let large = Memory::new(vec![1; 200], 10);
    let why = copy_parts(&large, "a.mp4", &dest, 100).await.unwrap_err();
    assert!(why.contains("over"), "{why}");
    assert_eq!(*large.asked.lock().unwrap(), [0], "nothing more is read");

    let mut growing = Memory::new(vec![1; 50], 10);
    growing.grow_at = Some(20);
    let why = copy_parts(&growing, "a.mp4", &dest, 100).await.unwrap_err();
    assert!(why.contains("changed"), "{why}");
}

#[test]
fn a_machine_path_is_under_its_workspace() {
    assert_eq!(
        machine_path("generated/clip.mp4"),
        Path::new(WORKSPACE_DIR).join("generated/clip.mp4")
    );
    // An absolute path stays as written, for `CloudHub` to refuse
    // unless it is under the workspace.
    assert_eq!(machine_path("/etc/passwd"), Path::new("/etc/passwd"));
}

#[test]
fn the_media_hub_tools_are_named() {
    for tool in [
        "publish_media",
        "generate_image",
        "generate_video",
        "generate_3d_model",
    ] {
        assert!(is_media_hub_tool(tool), "{tool}");
    }
    assert!(!is_media_hub_tool("post_to_channel"));
}

#[test]
fn hub_tools_take_the_media_tools_schemas_and_never_run_read_only() {
    let tool = hub_tool(generate::definition(GenerationKind::Video), 1);
    assert_eq!(tool.name, "generate_video");
    assert!(!tool.read_only);
    assert_eq!(tool.input_schema["required"], serde_json::json!(["prompt"]));
}
