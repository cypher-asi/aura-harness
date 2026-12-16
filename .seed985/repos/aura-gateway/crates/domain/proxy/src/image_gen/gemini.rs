//! Google Gemini image generation.

use super::fetch::fetch_image_as_base64;
use super::*;

/// Generate an image using Google Gemini.
pub async fn generate_gemini(
    client: &reqwest::Client,
    api_key: &str,
    prompt: &str,
    size: &str,
    images: Option<&[ImageInput]>,
    _is_iteration: bool,
) -> Result<GeneratedImage, String> {
    // Add size instruction
    let size_instruction = match size {
        "1024x1024" | "256x256" | "512x512" => " Generate a square image (1:1 aspect ratio).",
        "1536x1024" => " Generate a landscape image (3:2 aspect ratio).",
        "1024x1536" => " Generate a portrait image (2:3 aspect ratio).",
        _ => "",
    };

    let prompt_with_size = format!("{prompt}{size_instruction}");

    // Build content parts
    let mut parts = Vec::new();

    // Add reference images if provided
    if let Some(imgs) = images {
        for img in imgs {
            if let Ok((data, mime)) = fetch_image_as_base64(client, img.url()).await {
                parts.push(serde_json::json!({
                    "inlineData": {
                        "mimeType": mime,
                        "data": data
                    }
                }));
            }
        }
    }

    // Add text prompt
    parts.push(serde_json::json!({ "text": prompt_with_size }));

    let body = serde_json::json!({
        "contents": [{
            "parts": parts
        }],
        "generationConfig": {
            "responseModalities": ["TEXT", "IMAGE"]
        }
    });

    let url = "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash-image:generateContent";

    let resp = client
        .post(url)
        .header("content-type", "application/json")
        .header("x-goog-api-key", api_key)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Gemini request failed: {e}"))?;

    if !resp.status().is_success() {
        let error = resp.text().await.unwrap_or_default();
        return Err(format!("Gemini error: {error}"));
    }

    let data: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {e}"))?;

    // Extract image from response
    let parts = data
        .pointer("/candidates/0/content/parts")
        .and_then(|p| p.as_array())
        .ok_or("No parts in Gemini response")?;

    for part in parts {
        if let Some(inline_data) = part.get("inlineData") {
            let b64 = inline_data["data"]
                .as_str()
                .ok_or("No data in inlineData")?
                .to_string();
            let mime = inline_data["mimeType"]
                .as_str()
                .unwrap_or("image/png")
                .to_string();

            return Ok(GeneratedImage {
                base64_data: b64,
                mime_type: mime,
                model: "gemini-2.5-flash-image".to_string(),
                provider: "google".to_string(),
            });
        }
    }

    Err("No image found in Gemini response".to_string())
}
