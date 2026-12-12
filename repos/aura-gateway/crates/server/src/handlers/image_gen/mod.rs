//! Image generation handler — generates images via OpenAI or Gemini, uploads to S3.

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use aura_gateway_auth::{AuthUser, AuthUserOrGuest};
use aura_gateway_core::AppError;
use aura_gateway_proxy::{billing, image_gen, s3, storage};

use crate::state::AppState;

mod stream;

pub use self::stream::*;

fn image_cost_cents(model: &str, size: &str, quality: Option<&str>) -> i64 {
    let quality = quality.map(str::trim).map(str::to_ascii_lowercase);
    let is_square = size == "1024x1024";
    let provider_cost_usd: f64 = match model {
        "gpt-image-2" => match quality.as_deref() {
            Some("low") => {
                if is_square {
                    0.006
                } else {
                    0.005
                }
            }
            Some("medium") => {
                if is_square {
                    0.053
                } else {
                    0.041
                }
            }
            // `auto`, omitted, and invalid values are conservatively quoted at high quality.
            _ => {
                if is_square {
                    0.211
                } else {
                    0.165
                }
            }
        },
        "gpt-image-1" => match quality.as_deref() {
            Some("low") => {
                if is_square {
                    0.011
                } else {
                    0.016
                }
            }
            Some("medium") => {
                if is_square {
                    0.042
                } else {
                    0.063
                }
            }
            _ => {
                if is_square {
                    0.167
                } else {
                    0.250
                }
            }
        },
        "dall-e-3" => match quality.as_deref() {
            Some("standard") => {
                if is_square {
                    0.040
                } else {
                    0.080
                }
            }
            _ => {
                if is_square {
                    0.080
                } else {
                    0.120
                }
            }
        },
        "dall-e-2" => match size {
            "256x256" => 0.016,
            "512x512" => 0.018,
            _ => 0.020,
        },
        // Gemini 2.5 Flash Image is $0.039 for a 1024px generated image.
        "gemini-nano-banana" => 0.039,
        _ => 0.211,
    };
    (provider_cost_usd * 100.0 * 1.20).round().max(1.0) as i64
}

/// POST /v1/generate-image — Generate an image.
pub async fn generate_image(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(input): Json<image_gen::GenerateImageRequest>,
) -> Result<Response, AppError> {
    // Validate prompt
    if input.prompt.trim().is_empty() {
        return Err(AppError::BadRequest("Prompt must not be empty".into()));
    }

    // Check S3 is configured
    let s3_config = state
        .s3_config
        .as_ref()
        .ok_or_else(|| AppError::Internal("Image generation not configured (S3)".into()))?;

    // Rate limit
    if let Err(retry_after) = state.rate_limiter.check(&auth.user_id) {
        tracing::warn!(user_id = %auth.user_id, retry_after, "Rate limited");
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

    // Resolve model + provider
    let (model, provider) =
        image_gen::resolve_image_model(input.model.as_deref(), input.prompt_mode.as_deref());

    let cost_cents = image_cost_cents(model, &input.size, input.quality.as_deref());

    // Pre-check credits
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

    // Generate image
    let generated = match provider {
        "google" => {
            let api_key = state
                .google_api_key
                .as_ref()
                .ok_or_else(|| AppError::BadRequest("Google API key not configured".into()))?;
            image_gen::generate_gemini(
                &state.http_client,
                api_key,
                &input.prompt,
                &input.size,
                input.images.as_deref(),
                input.is_iteration,
            )
            .await
            .map_err(AppError::ProviderError)?
        }
        _ => {
            let api_key = state
                .openai_api_key
                .as_ref()
                .ok_or_else(|| AppError::BadRequest("OpenAI API key not configured".into()))?;
            image_gen::generate_openai(
                &state.http_client,
                api_key,
                &image_gen::OpenAiImageRequest {
                    prompt: &input.prompt,
                    size: &input.size,
                    model,
                    quality: input.quality.as_deref(),
                    images: input.images.as_deref(),
                },
            )
            .await
            .map_err(AppError::ProviderError)?
        }
    };

    // Decode base64 to bytes
    let image_bytes = base64::Engine::decode(
        &base64::engine::general_purpose::STANDARD,
        &generated.base64_data,
    )
    .map_err(|e| AppError::Internal(format!("Failed to decode image: {e}")))?;

    // Apply watermark if available
    let final_bytes = if let Some(ref wm_bytes) = state.watermark_bytes {
        match s3::apply_watermark(&image_bytes, wm_bytes) {
            Ok(watermarked) => watermarked,
            Err(e) => {
                tracing::warn!(error = %e, "Watermarking failed, using original");
                image_bytes.clone()
            }
        }
    } else {
        image_bytes.clone()
    };

    // Upload watermarked image to S3
    let image_url = s3_config
        .upload_bytes(final_bytes, &auth.user_id, "image/png", "png")
        .await
        .map_err(|e| AppError::Internal(format!("S3 upload failed: {e}")))?;

    // Upload original (unwatermarked) to S3
    let original_url = s3_config
        .upload_bytes(image_bytes, &auth.user_id, "image/png", "png")
        .await
        .map_err(|e| AppError::Internal(format!("S3 upload failed: {e}")))?;

    // Debit credits (fire-and-forget)
    {
        let client = state.http_client.clone();
        let billing_url = state.z_billing_url.clone();
        let billing_key = state.z_billing_api_key.clone();
        let user_id = auth.user_id.clone();
        let model_owned = model.to_string();
        let provider_owned = provider.to_string();
        crate::background::spawn(async move {
            if let Err(e) = billing::report_image_usage(
                &client,
                &billing_url,
                &billing_key,
                &billing::ImageUsage {
                    event_id: &uuid::Uuid::new_v4().to_string(),
                    user_id: &user_id,
                    provider: &provider_owned,
                    model: &model_owned,
                    cost_cents,
                },
            )
            .await
            {
                tracing::warn!(error = %e, "Failed to debit credits for image generation");
            }
        });
    }

    // Auto-store artifact in aura-storage (fire-and-forget)
    if let Some(ref project_id) = input.project_id {
        if let (Some(ref storage_url), Some(ref storage_token)) =
            (&state.aura_storage_url, &state.aura_storage_token)
        {
            let client = state.http_client.clone();
            let url = storage_url.clone();
            let token = storage_token.clone();
            let pid = project_id.clone();
            let uid = auth.user_id.clone();
            let asset = image_url.clone();
            let orig = original_url.clone();
            let name = input.name.clone();
            let prompt = input.prompt.clone();
            let pm = input.prompt_mode.clone();
            let m = model.to_string();
            let p = provider.to_string();
            let is_iter = input.is_iteration;
            let parent = input.parent_id.clone();
            crate::background::spawn(async move {
                storage::store_artifact(
                    &client,
                    &url,
                    &token,
                    &storage::NewArtifact {
                        project_id: &pid,
                        created_by: &uid,
                        artifact_type: "image",
                        asset_url: &asset,
                        thumbnail_url: None,
                        original_url: Some(&orig),
                        name: name.as_deref(),
                        prompt: Some(&prompt),
                        prompt_mode: pm.as_deref(),
                        model: &m,
                        provider: &p,
                        is_iteration: is_iter,
                        parent_id: parent.as_deref(),
                    },
                )
                .await;
            });
        }
    }

    let response = image_gen::GenerateImageResponse {
        success: true,
        image_url,
        original_url: Some(original_url),
        meta: image_gen::ImageMeta {
            model: model.to_string(),
            size: input.size.clone(),
            prompt: input.prompt,
            provider: provider.to_string(),
            created: chrono::Utc::now().timestamp(),
        },
    };

    Ok(Json(response).into_response())
}

/// GET /v1/generate-image/config — Available models and ETAs.
pub async fn generate_image_config(_auth: AuthUser) -> Json<image_gen::ImageGenConfig> {
    Json(image_gen::get_config())
}

#[cfg(test)]
mod pricing_tests {
    use super::image_cost_cents;

    #[test]
    fn prices_openai_images_by_quality_and_size() {
        assert_eq!(
            image_cost_cents("gpt-image-2", "1024x1024", Some("medium")),
            6
        );
        assert_eq!(
            image_cost_cents("gpt-image-2", "1536x1024", Some("high")),
            20
        );
        assert_eq!(
            image_cost_cents("gpt-image-1", "1024x1024", Some("medium")),
            5
        );
        assert_eq!(
            image_cost_cents("gpt-image-1", "1024x1536", Some("high")),
            30
        );
        assert_eq!(
            image_cost_cents("dall-e-3", "1792x1024", Some("standard")),
            10
        );
    }

    #[test]
    fn prices_gemini_flash_image_at_its_current_per_image_rate() {
        assert_eq!(image_cost_cents("gemini-nano-banana", "1024x1024", None), 5);
    }
}
