//! What the generate tools ask aura-gateway for, and what its stream
//! answers: the tools' arguments as the gateway's request bodies, and its
//! server-sent events read for the finished asset's URL. Pure: nothing
//! here does I/O.

use aura_core_types::media::MediaFormat;
use serde_json::{json, Value};

/// The kind of media a generate tool makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationKind {
    /// `generate_image`: OpenAI GPT Image or Gemini, as the gateway picks
    Image,
    /// `generate_video`: Veo 3.1 Fast by default, or Seedance
    Video,
    /// `generate_3d_model`: Tripo, from an image
    Model,
}

impl GenerationKind {
    /// Every kind, in the order the tools are listed.
    pub const ALL: [Self; 3] = [Self::Image, Self::Video, Self::Model];

    /// The tool that makes it.
    #[must_use]
    pub const fn tool_name(self) -> &'static str {
        match self {
            Self::Image => "generate_image",
            Self::Video => "generate_video",
            Self::Model => "generate_3d_model",
        }
    }

    /// The kind `tool` makes, if it is a generate tool.
    #[must_use]
    pub fn of_tool(tool: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.tool_name() == tool)
    }

    /// aura-gateway's streaming route for it.
    #[must_use]
    pub const fn route(self) -> &'static str {
        match self {
            Self::Image => "/v1/generate-image/stream",
            Self::Video => "/v1/generate-video/stream",
            Self::Model => "/v1/generate-3d/stream",
        }
    }

    /// The format a result is taken as when its URL doesn't say.
    #[must_use]
    pub const fn default_format(self) -> MediaFormat {
        match self {
            Self::Image => MediaFormat::Png,
            Self::Video => MediaFormat::Mp4,
            Self::Model => MediaFormat::Glb,
        }
    }

    /// The fields of the completed event that hold the asset's URL, best
    /// first: an image's original before the gateway's resize.
    const fn url_fields(self) -> &'static [&'static str] {
        match self {
            Self::Image => &["originalUrl", "imageUrl", "image_url"],
            Self::Video => &["video_url", "videoUrl"],
            Self::Model => &["glbUrl", "glb_url"],
        }
    }
}

/// What a generate tool was asked for, read from its arguments.
#[derive(Debug, Clone, PartialEq)]
pub struct GenerationArgs {
    /// What it makes
    pub kind: GenerationKind,
    /// The body for the gateway, all but a 3D model's image
    pub body: Value,
    /// A 3D model's source image: a workspace path or an `https` URL
    pub image: Option<String>,
    /// The file name the result is saved as, without its extension
    pub stem: String,
}

/// Image sizes the gateway's models take.
const IMAGE_SIZES: [&str; 4] = ["1024x1024", "1536x1024", "1024x1536", "auto"];

/// Longest prompt passed on, in bytes.
const MAX_PROMPT_BYTES: usize = 8 * 1024;

/// The arguments of a call of `kind`'s tool.
///
/// # Errors
/// What is wrong with them, for the model to fix.
pub fn parse_args(kind: GenerationKind, args: &Value) -> Result<GenerationArgs, String> {
    let text = |key: &str| args.get(key).and_then(Value::as_str).map(str::trim);
    let prompt = text("prompt").filter(|p| !p.is_empty());
    let mut body = json!({});
    match (kind, prompt) {
        (GenerationKind::Model, _) => {}
        (_, None) => return Err("prompt is required".to_string()),
        (_, Some(prompt)) if prompt.len() > MAX_PROMPT_BYTES => {
            return Err(format!("prompt is over {MAX_PROMPT_BYTES} bytes"))
        }
        _ => {}
    }
    if let Some(prompt) = prompt {
        body["prompt"] = json!(prompt);
    }
    if let Some(model) = text("model").filter(|m| !m.is_empty()) {
        body["model"] = json!(model);
    }
    let image = match kind {
        GenerationKind::Image => image_options(&mut body, args)?,
        GenerationKind::Video => video_options(&mut body, args)?,
        GenerationKind::Model => Some(
            text("image")
                .filter(|i| !i.is_empty())
                .ok_or("image is required: a workspace path or an https URL")?
                .to_string(),
        ),
    };
    let stem = file_stem(text("name").or(prompt).unwrap_or(match kind {
        GenerationKind::Model => "model",
        _ => "media",
    }));
    Ok(GenerationArgs {
        kind,
        body,
        image,
        stem,
    })
}

fn image_options(body: &mut Value, args: &Value) -> Result<Option<String>, String> {
    let size = args
        .get("size")
        .and_then(Value::as_str)
        .unwrap_or("1024x1024");
    if !IMAGE_SIZES.contains(&size) {
        return Err(format!("size is one of {}", IMAGE_SIZES.join(", ")));
    }
    body["size"] = json!(size);
    if let Some(quality) = args.get("quality").and_then(Value::as_str) {
        if !["low", "medium", "high", "auto"].contains(&quality) {
            return Err("quality is one of low, medium, high, auto".to_string());
        }
        body["quality"] = json!(quality);
    }
    Ok(None)
}

fn video_options(body: &mut Value, args: &Value) -> Result<Option<String>, String> {
    let aspect = args
        .get("aspect_ratio")
        .and_then(Value::as_str)
        .unwrap_or("16:9");
    if !["16:9", "9:16"].contains(&aspect) {
        return Err("aspect_ratio is 16:9 or 9:16".to_string());
    }
    let resolution = args
        .get("resolution")
        .and_then(Value::as_str)
        .unwrap_or("720p");
    if !["720p", "1080p"].contains(&resolution) {
        return Err("resolution is 720p or 1080p".to_string());
    }
    let duration = args
        .get("duration_seconds")
        .map_or(Some(8), Value::as_u64)
        .filter(|d| (4..=12).contains(d))
        .ok_or("duration_seconds is a whole number from 4 to 12")?;
    let audio = args
        .get("generate_audio")
        .map_or(Some(true), Value::as_bool)
        .ok_or("generate_audio is true or false")?;
    body["aspectRatio"] = json!(aspect);
    body["resolution"] = json!(resolution);
    body["durationSeconds"] = json!(duration);
    body["generateAudio"] = json!(audio);
    Ok(None)
}

/// A short file name made of `text`: lowercase letters, digits and `-`,
/// at most 40 characters; `media` when nothing is left.
#[must_use]
pub fn file_stem(text: &str) -> String {
    let mut stem = String::new();
    for c in text.chars().flat_map(char::to_lowercase) {
        if c.is_ascii_alphanumeric() {
            stem.push(c);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
        if stem.len() >= 40 {
            break;
        }
    }
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() {
        "media".to_string()
    } else {
        stem.to_string()
    }
}

/// What one event of the gateway's stream says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamEvent {
    /// Still working; what it says it is doing
    Progress(String),
    /// Done: the asset's URL
    Completed(String),
    /// Failed: the gateway's code and message
    Failed {
        /// Its error code
        code: String,
        /// What it said
        message: String,
    },
}

/// The next whole event of `buffer`, taken off it.
pub fn pop_frame(buffer: &mut String) -> Option<String> {
    let lf = buffer.find("\n\n").map(|at| (at, 2));
    let crlf = buffer.find("\r\n\r\n").map(|at| (at, 4));
    let (at, len) = match (lf, crlf) {
        (Some(a), Some(b)) => a.min(b),
        (one, other) => one.or(other)?,
    };
    let frame = buffer[..at].to_string();
    buffer.drain(..at + len);
    Some(frame)
}

/// What `frame`, one event of a stream for `kind`, says; `None` for one
/// that says nothing a tool waits for.
#[must_use]
pub fn parse_frame(kind: GenerationKind, frame: &str) -> Option<StreamEvent> {
    let data: Vec<&str> = frame
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|rest| rest.strip_prefix(' ').unwrap_or(rest))
        .collect();
    let event: Value = serde_json::from_str(&data.join("\n")).ok()?;
    let field = |key: &str| event.get(key).and_then(Value::as_str);
    match field("type")? {
        "completed" => {
            let url = kind.url_fields().iter().find_map(|key| field(key))?;
            Some(StreamEvent::Completed(url.to_string()))
        }
        "error" => Some(StreamEvent::Failed {
            code: field("code").unwrap_or("GENERATION_FAILED").to_string(),
            message: field("message").unwrap_or("generation failed").to_string(),
        }),
        "progress" | "submitted" | "start" => Some(StreamEvent::Progress(
            field("message").unwrap_or("").to_string(),
        )),
        _ => None,
    }
}

/// The format of the asset at `url`, from its path's extension, else
/// `kind`'s default.
#[must_use]
pub fn format_of_url(kind: GenerationKind, url: &str) -> MediaFormat {
    let path = url.split(['?', '#']).next().unwrap_or(url);
    path.rsplit_once('/')
        .map_or(path, |(_, last)| last)
        .rsplit_once('.')
        .and_then(|(_, ext)| MediaFormat::from_extension(ext))
        .filter(|format| format.kind() == default_kind(kind))
        .unwrap_or(kind.default_format())
}

fn default_kind(kind: GenerationKind) -> aura_core_types::media::MediaKind {
    kind.default_format().kind()
}
