//! Image generation clients for OpenAI and Gemini.

use serde::{Deserialize, Serialize};

mod fetch;
mod gemini;
mod openai;

pub use self::gemini::generate_gemini;
pub use self::openai::{generate_openai, generate_openai_stream};

/// Image generation request.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateImageRequest {
    pub prompt: String,
    #[serde(default = "default_size")]
    pub size: String,
    pub model: Option<String>,
    /// Caller-requested image quality. Validated per model in
    /// [`resolve_quality`]; ignored when absent or unsupported.
    pub quality: Option<String>,
    pub images: Option<Vec<ImageInput>>,
    pub prompt_mode: Option<String>,
    #[serde(default)]
    pub is_iteration: bool,
    pub project_id: Option<String>,
    pub parent_id: Option<String>,
    pub name: Option<String>,
}

fn default_size() -> String {
    "1024x1024".to_string()
}

/// What to ask OpenAI's image API for: reference `images`, when present
/// and non-empty, turn the request into an edit.
#[derive(Debug, Clone, Copy)]
pub struct OpenAiImageRequest<'a> {
    pub prompt: &'a str,
    pub size: &'a str,
    pub model: &'a str,
    pub quality: Option<&'a str>,
    pub images: Option<&'a [ImageInput]>,
}

/// Image input — either a URL or base64 data URL.
#[derive(Debug, Deserialize, Clone)]
#[serde(untagged)]
pub enum ImageInput {
    Url(String),
    Object { url: String, name: Option<String> },
}

impl ImageInput {
    pub fn url(&self) -> &str {
        match self {
            ImageInput::Url(u) => u,
            ImageInput::Object { url, .. } => url,
        }
    }
}

/// Image generation response.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateImageResponse {
    pub success: bool,
    pub image_url: String,
    pub original_url: Option<String>,
    pub meta: ImageMeta,
}

/// Image generation metadata.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageMeta {
    pub model: String,
    pub size: String,
    pub prompt: String,
    pub provider: String,
    pub created: i64,
}

/// Config for available models.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageGenConfig {
    pub models: Vec<ImageModelConfig>,
    pub default_model: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageModelConfig {
    pub id: String,
    pub name: String,
    pub provider: String,
    pub eta_ms: u64,
    pub supports_references: bool,
}

pub fn get_config() -> ImageGenConfig {
    ImageGenConfig {
        default_model: "gpt-image-2".to_string(),
        models: vec![
            ImageModelConfig {
                id: "gpt-image-2".to_string(),
                name: "GPT Image 2".to_string(),
                provider: "openai".to_string(),
                eta_ms: 20000,
                supports_references: true,
            },
            ImageModelConfig {
                id: "gpt-image-1".to_string(),
                name: "GPT Image 1".to_string(),
                provider: "openai".to_string(),
                eta_ms: 20000,
                supports_references: true,
            },
            ImageModelConfig {
                id: "dall-e-3".to_string(),
                name: "DALL-E 3".to_string(),
                provider: "openai".to_string(),
                eta_ms: 15000,
                supports_references: false,
            },
            ImageModelConfig {
                id: "gemini-nano-banana".to_string(),
                name: "Gemini Flash Image".to_string(),
                provider: "google".to_string(),
                eta_ms: 25000,
                supports_references: true,
            },
        ],
    }
}

/// Resolve the OpenAI `quality` parameter for a model, honoring a
/// caller-supplied preference when it is valid for that model.
///
/// GPT Image models accept `low` / `medium` / `high` / `auto` (defaulting
/// to `high` for backward compatibility when nothing valid is requested).
/// DALL-E 3 accepts `standard` / `hd` (defaulting to `hd`). Other models
/// have no quality parameter.
fn resolve_quality(model: &str, requested: Option<&str>) -> Option<String> {
    let normalized = requested.map(|s| s.trim().to_ascii_lowercase());
    match model {
        "gpt-image-1" | "gpt-image-2" => Some(
            normalized
                .filter(|q| matches!(q.as_str(), "low" | "medium" | "high" | "auto"))
                .unwrap_or_else(|| "high".to_string()),
        ),
        "dall-e-3" => Some(
            normalized
                .filter(|q| matches!(q.as_str(), "standard" | "hd"))
                .unwrap_or_else(|| "hd".to_string()),
        ),
        _ => None,
    }
}

/// Result from image generation — base64 image data.
pub struct GeneratedImage {
    pub base64_data: String,
    pub mime_type: String,
    pub model: String,
    pub provider: String,
}

/// SSE event types for streaming image generation.
#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ImageStreamEvent {
    #[serde(rename = "start")]
    Start { ts: String },
    #[serde(rename = "progress")]
    Progress { percent: u32, message: String },
    #[serde(rename = "partial-image")]
    PartialImage { data: String },
    #[serde(rename = "completed")]
    Completed {
        #[serde(rename = "imageUrl")]
        image_url: String,
        #[serde(rename = "originalUrl")]
        original_url: Option<String>,
        #[serde(rename = "artifactId", skip_serializing_if = "Option::is_none")]
        artifact_id: Option<String>,
        meta: ImageMeta,
    },
    #[serde(rename = "error")]
    Error { code: String, message: String },
}

/// Resolve which provider/model to use.
/// If promptMode is set, it overrides explicit model selection (matching original AURA):
/// - "new" or "remix" → gpt-image-1
/// - "edit" → gemini-nano-banana
pub fn resolve_image_model(
    model: Option<&str>,
    prompt_mode: Option<&str>,
) -> (&'static str, &'static str) {
    // promptMode takes precedence if set
    if let Some(mode) = prompt_mode {
        return match mode {
            "new" | "remix" => ("gpt-image-1", "openai"),
            "edit" => ("gemini-nano-banana", "google"),
            _ => ("gpt-image-1", "openai"),
        };
    }

    match model {
        Some("gemini-nano-banana") | Some("gemini") => ("gemini-nano-banana", "google"),
        Some("dall-e-3") => ("dall-e-3", "openai"),
        Some("dall-e-2") => ("dall-e-2", "openai"),
        Some("gpt-image-1") => ("gpt-image-1", "openai"),
        Some("gpt-image-2") => ("gpt-image-2", "openai"),
        Some("gpt-4o") => ("gpt-4o", "openai"),
        _ => ("gpt-image-2", "openai"),
    }
}
