//! OpenAI image generation: create, edit (reference images) and streaming.

use super::fetch::fetch_image_bytes;
use super::*;

/// Generate an image using OpenAI's API.
pub async fn generate_openai(
    client: &reqwest::Client,
    api_key: &str,
    request: &OpenAiImageRequest<'_>,
) -> Result<GeneratedImage, String> {
    let OpenAiImageRequest {
        prompt,
        size,
        model,
        quality,
        images,
    } = *request;
    let has_images = images.is_some_and(|imgs| !imgs.is_empty());

    if has_images {
        generate_openai_edit(
            client,
            api_key,
            prompt,
            size,
            model,
            quality,
            images.unwrap(),
        )
        .await
    } else {
        generate_openai_create(client, api_key, prompt, size, model, quality).await
    }
}

/// OpenAI image generation (no reference images).
async fn generate_openai_create(
    client: &reqwest::Client,
    api_key: &str,
    prompt: &str,
    size: &str,
    model: &str,
    quality: Option<&str>,
) -> Result<GeneratedImage, String> {
    let mut body = serde_json::json!({
        "model": model,
        "prompt": prompt,
        "size": size,
        "n": 1
    });
    if let Some(q) = resolve_quality(model, quality) {
        body["quality"] = serde_json::Value::String(q);
    }

    let resp = client
        .post("https://api.openai.com/v1/images/generations")
        .header("authorization", format!("Bearer {api_key}"))
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("OpenAI request failed: {e}"))?;

    if !resp.status().is_success() {
        let error = resp.text().await.unwrap_or_default();
        return Err(format!("OpenAI error: {error}"));
    }

    let data: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {e}"))?;

    let b64 = data["data"][0]["b64_json"]
        .as_str()
        .ok_or("No image data in response")?
        .to_string();

    Ok(GeneratedImage {
        base64_data: b64,
        mime_type: "image/png".to_string(),
        model: model.to_string(),
        provider: "openai".to_string(),
    })
}

/// OpenAI image edit (with reference images).
async fn generate_openai_edit(
    client: &reqwest::Client,
    api_key: &str,
    prompt: &str,
    size: &str,
    model: &str,
    quality: Option<&str>,
    images: &[ImageInput],
) -> Result<GeneratedImage, String> {
    // Fetch first reference image as bytes
    let image_url = images[0].url();
    let image_bytes = fetch_image_bytes(client, image_url).await?;

    // Build multipart form
    let mut form = reqwest::multipart::Form::new()
        .text("model", model.to_string())
        .text("prompt", prompt.to_string())
        .text("size", size.to_string())
        .part(
            "image",
            reqwest::multipart::Part::bytes(image_bytes)
                .file_name("image.png")
                .mime_str("image/png")
                .map_err(|e| format!("MIME error: {e}"))?,
        );
    if let Some(q) = resolve_quality(model, quality) {
        form = form.text("quality", q);
    }

    let resp = client
        .post("https://api.openai.com/v1/images/edits")
        .header("authorization", format!("Bearer {api_key}"))
        .multipart(form)
        .send()
        .await
        .map_err(|e| format!("OpenAI edit request failed: {e}"))?;

    if !resp.status().is_success() {
        let error = resp.text().await.unwrap_or_default();
        // Fallback to generation without references
        tracing::warn!("OpenAI edit failed, falling back to generation: {error}");
        return generate_openai_create(client, api_key, prompt, size, model, quality).await;
    }

    let data: serde_json::Value = resp.json().await.map_err(|e| format!("Parse error: {e}"))?;

    let b64 = data["data"][0]["b64_json"]
        .as_str()
        .ok_or("No image data in response")?
        .to_string();

    Ok(GeneratedImage {
        base64_data: b64,
        mime_type: "image/png".to_string(),
        model: model.to_string(),
        provider: "openai".to_string(),
    })
}

/// Generate an image using OpenAI with streaming (partial images).
pub async fn generate_openai_stream(
    client: &reqwest::Client,
    api_key: &str,
    request: &OpenAiImageRequest<'_>,
    event_tx: tokio::sync::mpsc::Sender<ImageStreamEvent>,
) -> Result<GeneratedImage, String> {
    let OpenAiImageRequest {
        prompt,
        size,
        model,
        quality,
        images,
    } = *request;
    let has_images = images.is_some_and(|imgs| !imgs.is_empty());

    // Send start event
    let _ = event_tx
        .send(ImageStreamEvent::Start {
            ts: chrono::Utc::now().to_rfc3339(),
        })
        .await;

    let _ = event_tx
        .send(ImageStreamEvent::Progress {
            percent: 10,
            message: "Generating image...".to_string(),
        })
        .await;

    // For streaming, OpenAI supports stream=true on images.generate
    // but the edit endpoint doesn't support streaming well.
    // Use non-streaming for edits, streaming for generation.
    if has_images {
        let _ = event_tx
            .send(ImageStreamEvent::Progress {
                percent: 30,
                message: "Processing reference images...".to_string(),
            })
            .await;

        let result = generate_openai_edit(
            client,
            api_key,
            prompt,
            size,
            model,
            quality,
            images.unwrap(),
        )
        .await?;

        let _ = event_tx
            .send(ImageStreamEvent::Progress {
                percent: 90,
                message: "Uploading...".to_string(),
            })
            .await;

        return Ok(result);
    }

    // Try streaming generation
    let mut body = serde_json::json!({
        "model": model,
        "prompt": prompt,
        "size": size,
        "n": 1,
        "stream": true,
        "partial_images": 2
    });
    if let Some(q) = resolve_quality(model, quality) {
        body["quality"] = serde_json::Value::String(q);
    }

    let resp = client
        .post("https://api.openai.com/v1/images/generations")
        .header("authorization", format!("Bearer {api_key}"))
        .header("content-type", "application/json")
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("OpenAI streaming request failed: {e}"))?;

    if !resp.status().is_success() {
        let error = resp.text().await.unwrap_or_default();
        return Err(format!("OpenAI error: {error}"));
    }

    // Parse SSE stream from OpenAI
    let mut final_b64 = String::new();
    let mut stream = resp.bytes_stream();

    use futures_util::StreamExt;
    let mut buffer = String::new();

    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("Stream error: {e}"))?;
        let text = String::from_utf8_lossy(&chunk);
        buffer.push_str(&text);

        // Process complete SSE lines
        while let Some(newline_pos) = buffer.find("\n\n") {
            let event_block = buffer[..newline_pos].to_string();
            buffer = buffer[newline_pos + 2..].to_string();

            // Parse event
            let mut event_type = String::new();
            let mut data = String::new();

            for line in event_block.lines() {
                if let Some(et) = line.strip_prefix("event: ") {
                    event_type = et.to_string();
                } else if let Some(d) = line.strip_prefix("data: ") {
                    data = d.to_string();
                }
            }

            if data == "[DONE]" {
                break;
            }

            if let Ok(value) = serde_json::from_str::<serde_json::Value>(&data) {
                match event_type.as_str() {
                    "image_generation.partial_image" | "image_edit.partial_image" => {
                        if let Some(b64) = value.get("b64_json").and_then(|v| v.as_str()) {
                            let _ = event_tx
                                .send(ImageStreamEvent::PartialImage {
                                    data: format!("data:image/png;base64,{b64}"),
                                })
                                .await;
                        }

                        let _ = event_tx
                            .send(ImageStreamEvent::Progress {
                                percent: 50,
                                message: "Refining...".to_string(),
                            })
                            .await;
                    }
                    "image_generation.completed" | "image_edit.completed" => {
                        if let Some(b64) = value.get("b64_json").and_then(|v| v.as_str()) {
                            final_b64 = b64.to_string();
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    if final_b64.is_empty() {
        return Err("No final image in stream".to_string());
    }

    let _ = event_tx
        .send(ImageStreamEvent::Progress {
            percent: 90,
            message: "Uploading...".to_string(),
        })
        .await;

    Ok(GeneratedImage {
        base64_data: final_b64,
        mime_type: "image/png".to_string(),
        model: model.to_string(),
        provider: "openai".to_string(),
    })
}
