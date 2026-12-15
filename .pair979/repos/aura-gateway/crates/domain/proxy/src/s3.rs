//! S3 upload service for generated images.

use aws_sdk_s3::Client as S3Client;
use base64::Engine;

/// S3 configuration.
#[derive(Clone)]
pub struct S3Config {
    pub client: S3Client,
    pub bucket: String,
    pub region: String,
}

/// The bucket's region, read before `AWS_REGION`.
pub const S3_REGION_ENV: &str = "S3_REGION";
/// The access key id for the bucket, read before the AWS default chain.
pub const S3_ACCESS_KEY_ID_ENV: &str = "S3_ACCESS_KEY_ID";
/// The secret access key that goes with [`S3_ACCESS_KEY_ID_ENV`].
pub const S3_SECRET_ACCESS_KEY_ENV: &str = "S3_SECRET_ACCESS_KEY";

/// The bucket's region: `S3_REGION`, else `AWS_REGION`, else `us-east-1`.
///
/// `S3_REGION` comes first because Vercel reserves the `AWS_*` names and
/// sets `AWS_REGION` to the function's own region, not the bucket's.
fn region_from(lookup: impl Fn(&str) -> Option<String>) -> String {
    [S3_REGION_ENV, "AWS_REGION"]
        .into_iter()
        .find_map(|name| lookup(name).filter(|value| !value.trim().is_empty()))
        .unwrap_or_else(|| "us-east-1".to_string())
}

/// Static credentials from `S3_ACCESS_KEY_ID` and `S3_SECRET_ACCESS_KEY`,
/// when both are set. Without them the AWS default chain is used, which
/// on Vercel finds the platform's own credentials, not the bucket's.
fn static_credentials(
    lookup: impl Fn(&str) -> Option<String>,
) -> Option<aws_sdk_s3::config::Credentials> {
    let id = lookup(S3_ACCESS_KEY_ID_ENV).filter(|value| !value.is_empty())?;
    let secret = lookup(S3_SECRET_ACCESS_KEY_ENV).filter(|value| !value.is_empty())?;
    Some(aws_sdk_s3::config::Credentials::new(
        id,
        secret,
        None,
        None,
        "aura-gateway-s3-env",
    ))
}

impl S3Config {
    /// Create S3 config from environment.
    pub async fn from_env() -> Option<Self> {
        Self::from_lookup(|name: &str| std::env::var(name).ok()).await
    }

    /// S3 config from the settings `lookup` finds: `None` without
    /// `S3_BUCKET_NAME`, in which case nothing else is read.
    pub async fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let bucket = lookup("S3_BUCKET_NAME").filter(|value| !value.trim().is_empty())?;
        let region = region_from(&lookup);

        let mut loader = aws_config::defaults(aws_config::BehaviorVersion::latest())
            .region(aws_config::Region::new(region.clone()));
        if let Some(credentials) = static_credentials(&lookup) {
            loader = loader.credentials_provider(credentials);
        }
        let config = loader.load().await;

        let client = S3Client::new(&config);

        Some(Self {
            client,
            bucket,
            region,
        })
    }

    /// Generate an S3 key for an uploaded asset.
    fn generate_key(user_id: &str, asset_type: &str, extension: &str) -> String {
        let timestamp = chrono::Utc::now().timestamp_millis();
        let random = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        format!("{asset_type}s/{user_id}/{timestamp}-{random}.{extension}")
    }

    /// Get the public URL for an S3 key.
    fn public_url(&self, key: &str) -> String {
        format!(
            "https://{}.s3.{}.amazonaws.com/{key}",
            self.bucket, self.region
        )
    }

    /// Detect content type and extension from base64 data URL prefix.
    fn detect_image_type(data_url: &str) -> (&'static str, &'static str) {
        if data_url.contains("image/jpeg") || data_url.contains("image/jpg") {
            ("image/jpeg", "jpg")
        } else if data_url.contains("image/webp") {
            ("image/webp", "webp")
        } else if data_url.contains("image/gif") {
            ("image/gif", "gif")
        } else {
            ("image/png", "png")
        }
    }

    /// Upload a base64-encoded image to S3.
    /// Returns the public URL.
    pub async fn upload_base64(&self, data_url: &str, user_id: &str) -> Result<String, String> {
        let (content_type, extension) = Self::detect_image_type(data_url);

        // Strip data URL prefix
        let base64_data = data_url
            .find(",")
            .map(|i| &data_url[i + 1..])
            .unwrap_or(data_url);

        let bytes = base64::engine::general_purpose::STANDARD
            .decode(base64_data)
            .map_err(|e| format!("Invalid base64: {e}"))?;

        let key = Self::generate_key(user_id, "image", extension);

        self.client
            .put_object()
            .bucket(&self.bucket)
            .key(&key)
            .body(bytes.into())
            .content_type(content_type)
            .metadata("userId", user_id)
            .metadata("uploadedAt", chrono::Utc::now().to_rfc3339())
            .send()
            .await
            .map_err(|e| format!("S3 upload failed: {e}"))?;

        Ok(self.public_url(&key))
    }

    /// Sanitize an optional key prefix: strip leading/trailing slashes and
    /// allow only `[a-zA-Z0-9/_-]`. Returns `None` when the result is empty.
    fn sanitize_prefix(prefix: Option<&str>) -> Option<String> {
        let prefix = prefix?;
        let cleaned: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-'))
            .collect();
        let trimmed = cleaned.trim_matches('/');
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    /// Generate a presigned PUT URL for direct client-side upload.
    ///
    /// When `prefix` is provided, the sanitized prefix is prepended to the
    /// generated object key (e.g. `blogs/uploads/{user_id}/...`).
    pub async fn presign_upload(
        &self,
        user_id: &str,
        content_type: &str,
        filename: &str,
        prefix: Option<&str>,
    ) -> Result<PresignedUpload, String> {
        const ALLOWED_TYPES: &[&str] = &[
            "image/jpeg",
            "image/png",
            "image/gif",
            "image/webp",
            "text/plain",
            "text/markdown",
        ];
        if !ALLOWED_TYPES.contains(&content_type) {
            return Err(format!("Unsupported content type: {content_type}"));
        }

        let extension = filename.rsplit('.').next().unwrap_or("bin");
        let base_key = Self::generate_key(user_id, "upload", extension);
        let key = match Self::sanitize_prefix(prefix) {
            Some(prefix) => format!("{prefix}/{base_key}"),
            None => base_key,
        };

        let presigning_config = aws_sdk_s3::presigning::PresigningConfig::builder()
            .expires_in(std::time::Duration::from_secs(900))
            .build()
            .map_err(|e| format!("Presigning config error: {e}"))?;

        let presigned = self
            .client
            .put_object()
            .bucket(&self.bucket)
            .key(&key)
            .content_type(content_type)
            .presigned(presigning_config)
            .await
            .map_err(|e| format!("Presigning failed: {e}"))?;

        Ok(PresignedUpload {
            upload_url: presigned.uri().to_string(),
            file_url: self.public_url(&key),
            key,
            expires_in: 900,
        })
    }

    /// Upload raw bytes to S3.
    /// Returns the public URL.
    pub async fn upload_bytes(
        &self,
        bytes: Vec<u8>,
        user_id: &str,
        content_type: &str,
        extension: &str,
    ) -> Result<String, String> {
        let asset_type = if extension == "glb" || content_type.contains("gltf") {
            "model"
        } else if extension == "mp4" || content_type.starts_with("video/") {
            "video"
        } else {
            "image"
        };
        let key = Self::generate_key(user_id, asset_type, extension);

        self.client
            .put_object()
            .bucket(&self.bucket)
            .key(&key)
            .body(bytes.into())
            .content_type(content_type)
            .metadata("userId", user_id)
            .metadata("uploadedAt", chrono::Utc::now().to_rfc3339())
            .send()
            .await
            .map_err(|e| format!("S3 upload failed: {e}"))?;

        Ok(self.public_url(&key))
    }
}

/// Result of a presigned upload URL generation.
#[derive(Clone, serde::Serialize)]
pub struct PresignedUpload {
    pub upload_url: String,
    pub file_url: String,
    pub key: String,
    pub expires_in: u64,
}

/// Apply a watermark to an image buffer.
/// Composites the watermark in the bottom-right corner.
/// Returns the watermarked image as PNG bytes.
pub fn apply_watermark(image_bytes: &[u8], watermark_bytes: &[u8]) -> Result<Vec<u8>, String> {
    use image::{GenericImageView, ImageReader};
    use std::io::Cursor;

    let main_img = ImageReader::new(Cursor::new(image_bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed to read image: {e}"))?
        .decode()
        .map_err(|e| format!("Failed to decode image: {e}"))?;

    let watermark = ImageReader::new(Cursor::new(watermark_bytes))
        .with_guessed_format()
        .map_err(|e| format!("Failed to read watermark: {e}"))?
        .decode()
        .map_err(|e| format!("Failed to decode watermark: {e}"))?;

    let (main_w, main_h) = main_img.dimensions();

    // Watermark sizing: 17.6% of main image width, max 352px
    let watermark_max_w = ((main_w as f64) * 0.176).min(352.0) as u32;
    let watermark_resized = watermark.resize(
        watermark_max_w,
        watermark_max_w, // will maintain aspect ratio
        image::imageops::FilterType::Lanczos3,
    );

    let (wm_w, wm_h) = watermark_resized.dimensions();

    // Position: bottom-right with 3% padding
    let padding = ((main_w as f64) * 0.03) as u32;
    let x = main_w.saturating_sub(wm_w + padding);
    let y = main_h.saturating_sub(wm_h + padding);

    let mut output = main_img.to_rgba8();
    image::imageops::overlay(
        &mut output,
        &watermark_resized.to_rgba8(),
        x as i64,
        y as i64,
    );

    let mut buf = Vec::new();
    let mut cursor = Cursor::new(&mut buf);
    output
        .write_to(&mut cursor, image::ImageFormat::Png)
        .map_err(|e| format!("Failed to encode watermarked image: {e}"))?;

    Ok(buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |name| map.get(name).cloned()
    }

    #[test]
    fn the_bucket_region_comes_before_the_platform_region() {
        let cases: [(&[(&str, &str)], &str); 4] = [
            (&[], "us-east-1"),
            (&[("AWS_REGION", "us-west-2")], "us-west-2"),
            (
                &[("AWS_REGION", "us-east-1"), ("S3_REGION", "eu-west-1")],
                "eu-west-1",
            ),
            (
                &[("S3_REGION", " "), ("AWS_REGION", "us-west-2")],
                "us-west-2",
            ),
        ];
        for (pairs, expected) in cases {
            assert_eq!(region_from(env(pairs)), expected, "{pairs:?}");
        }
    }

    #[test]
    fn static_credentials_need_both_halves() {
        assert!(static_credentials(env(&[])).is_none());
        assert!(static_credentials(env(&[("S3_ACCESS_KEY_ID", "id")])).is_none());
        let credentials = static_credentials(env(&[
            ("S3_ACCESS_KEY_ID", "id"),
            ("S3_SECRET_ACCESS_KEY", "secret"),
        ]))
        .unwrap();
        assert_eq!(credentials.access_key_id(), "id");
        assert_eq!(credentials.secret_access_key(), "secret");
    }
}
