//! Streaming image generation over SSE.

use super::*;

/// POST /v1/generate-image/stream — Stream image generation with SSE.
pub async fn generate_image_stream(
    auth: AuthUserOrGuest,
    State(state): State<AppState>,
    Json(input): Json<image_gen::GenerateImageRequest>,
) -> Result<Response, AppError> {
    if input.prompt.trim().is_empty() {
        return Err(AppError::BadRequest("Prompt must not be empty".into()));
    }

    let s3_config = state
        .s3_config
        .clone()
        .ok_or_else(|| AppError::Internal("Image generation not configured (S3)".into()))?;

    if let Err(retry_after) = state.rate_limiter.check(&auth.user_id) {
        return Ok((
            StatusCode::TOO_MANY_REQUESTS,
            [(axum::http::header::RETRY_AFTER, retry_after.to_string())],
            axum::body::Body::from(
                serde_json::json!({
                    "error": { "code": "RATE_LIMITED", "message": format!("Retry after {retry_after} seconds.") }
                })
                .to_string(),
            ),
        )
            .into_response());
    }

    let (model, provider) =
        image_gen::resolve_image_model(input.model.as_deref(), input.prompt_mode.as_deref());
    let model_owned = model.to_string();
    let provider_owned = provider.to_string();
    let is_iteration = input.is_iteration;

    let cost_cents = image_cost_cents(model, &input.size, input.quality.as_deref());

    // Public-guest requests skip billing — cost is capped by the
    // upstream rate limiter in aura-os-server.
    if !auth.is_public_guest() {
        let balance = billing::check_credits(
            &state.http_client,
            &state.z_billing_url,
            &state.z_billing_api_key,
            &auth.user_id,
            cost_cents,
            None,
            None,
        )
        .await?;

        if !balance.sufficient {
            return Err(AppError::InsufficientCredits {
                balance: balance.balance_cents,
                required: cost_cents,
            });
        }
    }

    let (event_tx, mut event_rx) = tokio::sync::mpsc::channel::<image_gen::ImageStreamEvent>(32);

    // Spawn the generation task
    let gen_state = state.clone();
    let gen_is_public_guest = auth.is_public_guest();
    let gen_user_id = auth.user_id.clone();
    let gen_prompt = input.prompt.clone();
    let gen_size = input.size.clone();
    let gen_quality = input.quality.clone();
    let gen_images = input.images.clone();
    let gen_model = model_owned.clone();
    let gen_provider = provider_owned.clone();
    let gen_project_id = input.project_id.clone();
    let gen_parent_id = input.parent_id.clone();
    let gen_name = input.name.clone();
    let gen_prompt_mode = input.prompt_mode.clone();
    let gen_is_iteration = input.is_iteration;
    let event_tx_clone = event_tx.clone();

    crate::background::spawn(async move {
        // Generate
        let generated = if gen_provider == "google" {
            let api_key = match gen_state.google_api_key.as_ref() {
                Some(k) => k,
                None => {
                    let _ = event_tx_clone
                        .send(image_gen::ImageStreamEvent::Error {
                            code: "CONFIG_ERROR".to_string(),
                            message: "Google API key not configured".to_string(),
                        })
                        .await;
                    return;
                }
            };
            // Gemini doesn't support streaming — use non-streaming with progress events
            let _ = event_tx_clone
                .send(image_gen::ImageStreamEvent::Start {
                    ts: chrono::Utc::now().to_rfc3339(),
                })
                .await;
            let _ = event_tx_clone
                .send(image_gen::ImageStreamEvent::Progress {
                    percent: 10,
                    message: "Generating with Gemini...".to_string(),
                })
                .await;

            match image_gen::generate_gemini(
                &gen_state.http_client,
                api_key,
                &gen_prompt,
                &gen_size,
                gen_images.as_deref(),
                is_iteration,
            )
            .await
            {
                Ok(img) => {
                    let _ = event_tx_clone
                        .send(image_gen::ImageStreamEvent::Progress {
                            percent: 80,
                            message: "Uploading...".to_string(),
                        })
                        .await;
                    img
                }
                Err(e) => {
                    let _ = event_tx_clone
                        .send(image_gen::ImageStreamEvent::Error {
                            code: "GENERATION_FAILED".to_string(),
                            message: e,
                        })
                        .await;
                    return;
                }
            }
        } else {
            let api_key = match gen_state.openai_api_key.as_ref() {
                Some(k) => k,
                None => {
                    let _ = event_tx_clone
                        .send(image_gen::ImageStreamEvent::Error {
                            code: "CONFIG_ERROR".to_string(),
                            message: "OpenAI API key not configured".to_string(),
                        })
                        .await;
                    return;
                }
            };

            match image_gen::generate_openai_stream(
                &gen_state.http_client,
                api_key,
                &image_gen::OpenAiImageRequest {
                    prompt: &gen_prompt,
                    size: &gen_size,
                    model: &gen_model,
                    quality: gen_quality.as_deref(),
                    images: gen_images.as_deref(),
                },
                event_tx_clone.clone(),
            )
            .await
            {
                Ok(img) => img,
                Err(e) => {
                    let _ = event_tx_clone
                        .send(image_gen::ImageStreamEvent::Error {
                            code: "GENERATION_FAILED".to_string(),
                            message: e,
                        })
                        .await;
                    return;
                }
            }
        };

        // Decode, watermark, upload
        let image_bytes = match base64::Engine::decode(
            &base64::engine::general_purpose::STANDARD,
            &generated.base64_data,
        ) {
            Ok(b) => b,
            Err(e) => {
                let _ = event_tx_clone
                    .send(image_gen::ImageStreamEvent::Error {
                        code: "DECODE_ERROR".to_string(),
                        message: format!("Failed to decode image: {e}"),
                    })
                    .await;
                return;
            }
        };

        let final_bytes = if let Some(ref wm_bytes) = gen_state.watermark_bytes {
            s3::apply_watermark(&image_bytes, wm_bytes).unwrap_or_else(|_| image_bytes.clone())
        } else {
            image_bytes.clone()
        };

        let image_url = match s3_config
            .upload_bytes(final_bytes, &gen_user_id, "image/png", "png")
            .await
        {
            Ok(url) => url,
            Err(e) => {
                let _ = event_tx_clone
                    .send(image_gen::ImageStreamEvent::Error {
                        code: "UPLOAD_ERROR".to_string(),
                        message: e,
                    })
                    .await;
                return;
            }
        };

        let original_url = s3_config
            .upload_bytes(image_bytes, &gen_user_id, "image/png", "png")
            .await
            .ok();

        // Debit credits (skip for public-guest)
        if !gen_is_public_guest {
            let _ = billing::report_image_usage(
                &gen_state.http_client,
                &gen_state.z_billing_url,
                &gen_state.z_billing_api_key,
                &billing::ImageUsage {
                    event_id: &uuid::Uuid::new_v4().to_string(),
                    user_id: &gen_user_id,
                    provider: &gen_provider,
                    model: &gen_model,
                    cost_cents,
                },
            )
            .await;
        }

        // Auto-store artifact and capture ID for the completed event
        let mut artifact_id = None;
        if let Some(ref pid) = gen_project_id {
            if let (Some(ref surl), Some(ref stok)) =
                (&gen_state.aura_storage_url, &gen_state.aura_storage_token)
            {
                artifact_id = storage::store_artifact(
                    &gen_state.http_client,
                    surl,
                    stok,
                    &storage::NewArtifact {
                        project_id: pid,
                        created_by: &gen_user_id,
                        artifact_type: "image",
                        asset_url: &image_url,
                        thumbnail_url: None,
                        original_url: original_url.as_deref(),
                        name: gen_name.as_deref(),
                        prompt: Some(&gen_prompt),
                        prompt_mode: gen_prompt_mode.as_deref(),
                        model: &gen_model,
                        provider: &gen_provider,
                        is_iteration: gen_is_iteration,
                        parent_id: gen_parent_id.as_deref(),
                    },
                )
                .await;
            }
        }

        let _ = event_tx_clone
            .send(image_gen::ImageStreamEvent::Completed {
                image_url,
                original_url,
                artifact_id,
                meta: image_gen::ImageMeta {
                    model: gen_model,
                    size: gen_size,
                    prompt: gen_prompt,
                    provider: gen_provider,
                    created: chrono::Utc::now().timestamp(),
                },
            })
            .await;
    });

    // Stream SSE events to client
    let stream = async_stream::stream! {
        while let Some(event) = event_rx.recv().await {
            let json = serde_json::to_string(&event).unwrap_or_default();
            let sse = format!("data: {json}\n\n");
            yield Ok::<_, std::convert::Infallible>(sse);
        }
    };

    Ok((
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                "text/event-stream".to_string(),
            ),
            (axum::http::header::CACHE_CONTROL, "no-cache".to_string()),
            (
                axum::http::header::HeaderName::from_static("x-accel-buffering"),
                "no".to_string(),
            ),
        ],
        axum::body::Body::from_stream(stream),
    )
        .into_response())
}
