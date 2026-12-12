//! 3D generation handler — submits image-to-3D tasks via Tripo, polls for results.

mod stream;

pub use self::stream::generate_3d_stream;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

use aura_gateway_auth::AuthUser;
use aura_gateway_core::AppError;
use aura_gateway_proxy::{billing, storage, tripo};

use crate::state::AppState;

/// POST /v1/generate-3d — Submit an image-to-3D generation task.
pub async fn generate_3d(
    auth: AuthUser,
    State(state): State<AppState>,
    Json(input): Json<tripo::Generate3dRequest>,
) -> Result<Response, AppError> {
    if input.image_url.trim().is_empty() {
        return Err(AppError::BadRequest("imageUrl must not be empty".into()));
    }

    let tripo_api_key = state
        .tripo_api_key
        .as_ref()
        .ok_or_else(|| AppError::Internal("Tripo not configured".into()))?;

    // Rate limit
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

    // Pre-check credits using the current Tripo V2 image-to-3D price.
    let balance = billing::check_credits(
        &state.http_client,
        &state.z_billing_url,
        &state.z_billing_api_key,
        &auth.user_id,
        tripo::IMAGE_TO_3D_COST_CENTS,
        None,
        None,
    )
    .await?;

    if !balance.sufficient {
        return Err(AppError::InsufficientCredits {
            balance: balance.balance_cents,
            required: tripo::IMAGE_TO_3D_COST_CENTS,
        });
    }

    // If image is base64/data URL, upload to S3 first (Tripo requires URL, base64 is unreliable)
    let image_url = if input.image_url.starts_with("data:") {
        let s3_config = state
            .s3_config
            .as_ref()
            .ok_or_else(|| AppError::Internal("S3 not configured for image upload".into()))?;

        s3_config
            .upload_base64(&input.image_url, &auth.user_id)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to upload image to S3: {e}")))?
    } else {
        input.image_url.clone()
    };

    // Submit task to Tripo
    let task_id = tripo::create_task(&state.http_client, tripo_api_key, &image_url)
        .await
        .map_err(AppError::ProviderError)?;

    // Debit credits (fire-and-forget)
    {
        let client = state.http_client.clone();
        let billing_url = state.z_billing_url.clone();
        let billing_key = state.z_billing_api_key.clone();
        let user_id = auth.user_id.clone();
        crate::background::spawn(async move {
            if let Err(e) = billing::report_image_usage(
                &client,
                &billing_url,
                &billing_key,
                &billing::ImageUsage {
                    event_id: &uuid::Uuid::new_v4().to_string(),
                    user_id: &user_id,
                    provider: "tripo",
                    model: "tripo-v2",
                    cost_cents: tripo::IMAGE_TO_3D_COST_CENTS,
                },
            )
            .await
            {
                tracing::warn!(error = %e, "Failed to debit credits for 3D generation");
            }
        });
    }

    // Background: poll for completion, re-upload GLB to S3, and store artifact
    if let Some(ref project_id) = input.project_id {
        if let (Some(ref storage_url), Some(ref storage_token)) =
            (&state.aura_storage_url, &state.aura_storage_token)
        {
            let client = state.http_client.clone();
            let api_key = tripo_api_key.clone();
            let tid = task_id.clone();
            let surl = storage_url.clone();
            let stok = storage_token.clone();
            let pid = project_id.clone();
            let uid = auth.user_id.clone();
            let name = input.name.clone();
            let prompt = input.prompt.clone();
            let parent = input.parent_id.clone();
            let s3 = state.s3_config.clone();
            let thumb = image_url.clone();
            crate::background::spawn(async move {
                match tripo::poll_task(&client, &api_key, &tid).await {
                    Ok(status) if status.status == "success" => {
                        if let Some(ref raw_glb_url) = status.glb_url {
                            // Re-upload GLB to S3 with retry — never store a raw Tripo URL.
                            // Uses User-Agent header (required by Tripo CDN), 10s timeout, 50MB limit.
                            let asset_url = if let Some(ref s3) = s3 {
                                let mut result = None;
                                for attempt in 1..=3u8 {
                                    match async {
                                        let resp = client
                                            .get(raw_glb_url)
                                            .header(
                                                "User-Agent",
                                                "Mozilla/5.0 (compatible; AuraBot/1.0)",
                                            )
                                            .timeout(std::time::Duration::from_secs(10))
                                            .send()
                                            .await
                                            .map_err(|e| format!("download: {e}"))?;
                                        if !resp.status().is_success() {
                                            return Err(format!(
                                                "download returned {}",
                                                resp.status()
                                            ));
                                        }
                                        let bytes = resp
                                            .bytes()
                                            .await
                                            .map_err(|e| format!("bytes: {e}"))?;
                                        if bytes.len() > 50 * 1024 * 1024 {
                                            return Err(format!(
                                                "GLB too large: {}MB",
                                                bytes.len() / 1024 / 1024
                                            ));
                                        }
                                        s3.upload_bytes(
                                            bytes.to_vec(),
                                            &uid,
                                            "model/gltf-binary",
                                            "glb",
                                        )
                                        .await
                                        .map_err(|e| format!("S3: {e}"))
                                    }
                                    .await
                                    {
                                        Ok(url) => {
                                            result = Some(url);
                                            break;
                                        }
                                        Err(e) => {
                                            tracing::warn!(attempt, error = %e, "GLB S3 re-upload attempt failed");
                                            if attempt < 3 {
                                                tokio::time::sleep(std::time::Duration::from_secs(
                                                    2,
                                                ))
                                                .await;
                                            }
                                        }
                                    }
                                }
                                result.unwrap_or_else(|| {
                                    tracing::error!("All S3 re-upload attempts failed, storing Tripo URL as fallback");
                                    raw_glb_url.clone()
                                })
                            } else {
                                raw_glb_url.clone()
                            };

                            storage::store_artifact(
                                &client,
                                &surl,
                                &stok,
                                &storage::NewArtifact {
                                    project_id: &pid,
                                    created_by: &uid,
                                    artifact_type: "model",
                                    asset_url: &asset_url,
                                    thumbnail_url: Some(thumb.as_str()),
                                    original_url: None,
                                    name: name.as_deref(),
                                    prompt: prompt.as_deref(),
                                    prompt_mode: None,
                                    model: "tripo-v2",
                                    provider: "tripo",
                                    is_iteration: false,
                                    parent_id: parent.as_deref(),
                                },
                            )
                            .await;
                        }
                    }
                    Ok(status) => {
                        tracing::warn!(task_id = %tid, status = %status.status, "3D generation did not succeed");
                    }
                    Err(e) => {
                        tracing::warn!(task_id = %tid, error = %e, "3D generation polling failed");
                    }
                }
            });
        }
    }

    let response = tripo::Generate3dResponse {
        success: true,
        task_id,
        eta_ms: 45000,
    };

    Ok(Json(response).into_response())
}

/// GET /v1/generate-3d/:taskId — Check status of a 3D generation task.
pub async fn get_3d_status(
    _auth: AuthUser,
    State(state): State<AppState>,
    Path(task_id): Path<String>,
) -> Result<Json<tripo::TaskStatusResponse>, AppError> {
    let tripo_api_key = state
        .tripo_api_key
        .as_ref()
        .ok_or_else(|| AppError::Internal("Tripo not configured".into()))?;

    let status = tripo::check_task_status(&state.http_client, tripo_api_key, &task_id)
        .await
        .map_err(AppError::ProviderError)?;

    Ok(Json(status))
}
