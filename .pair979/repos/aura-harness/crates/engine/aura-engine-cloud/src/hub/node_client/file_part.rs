//! A bounded range of a workspace file's raw bytes
//! (`/api/read-file-part`), for copying a large file, such as a video an
//! agent made, off the machine one part at a time.

use super::{failure_text, NodeClient};
use crate::CloudResult;
use aura_core_types::ErrorChain;

/// The most bytes one call asks for, as the node gives at most.
pub const MAX_FILE_PART: u64 = 4 * 1024 * 1024;

/// The header the node gives the file's whole size in.
const FILE_SIZE_HEADER: &str = "x-file-size";

/// One range of a file, and the file's whole size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilePart {
    /// The bytes read, at most what was asked for
    pub bytes: Vec<u8>,
    /// The file's whole size
    pub file_size: u64,
}

impl NodeClient {
    /// At most `len` (capped at [`MAX_FILE_PART`]) bytes of file `path`
    /// on the node, from `offset`.
    ///
    /// # Errors
    ///
    /// When the call fails, the node refuses the path, goes over boxd's
    /// exec API (which carries JSON only), or answers more bytes than
    /// were asked for or without the file's size.
    pub async fn read_file_part(&self, path: &str, offset: u64, len: u64) -> CloudResult<FilePart> {
        const OP: &str = "read file part";
        if self.exec.is_some() {
            return Err(self.fail(OP, "the node is reached over exec, which reads no bytes"));
        }
        let len = len.min(MAX_FILE_PART);
        let request = self
            .authed(reqwest::Method::GET, "/api/read-file-part")
            .query(&[
                ("path", path.to_string()),
                ("offset", offset.to_string()),
                ("len", len.to_string()),
            ]);
        let mut response = self.send_through(OP, request).await?;
        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_default();
            return Err(self.fail(OP, failure_text(&self.node, status, &body)));
        }
        let file_size = response
            .headers()
            .get(FILE_SIZE_HEADER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or_else(|| self.fail(OP, "the node gave no file size"))?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|err| self.fail(OP, ErrorChain(&err)))?
        {
            if (bytes.len() + chunk.len()) as u64 > len {
                return Err(self.fail(OP, "the node sent more than was asked for"));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(FilePart { bytes, file_size })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_config::BoxdToken;

    /// A node serving `body` as every part, with `size` as its size.
    async fn node(body: &'static [u8], size: Option<&'static str>) -> NodeClient {
        let app = axum::Router::new().route(
            "/api/read-file-part",
            axum::routing::get(move || async move {
                let mut response = axum::response::Response::new(axum::body::Body::from(body));
                if let Some(size) = size {
                    response
                        .headers_mut()
                        .insert(FILE_SIZE_HEADER, size.parse().unwrap());
                }
                response
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        NodeClient::new("n1", base, BoxdToken::new("t"))
    }

    #[tokio::test]
    async fn a_part_comes_back_with_the_file_size() {
        let part = node(b"abc", Some("10"))
            .await
            .read_file_part("clip.mp4", 0, 3)
            .await
            .unwrap();
        assert_eq!(
            part,
            FilePart {
                bytes: b"abc".to_vec(),
                file_size: 10
            }
        );
    }

    #[tokio::test]
    async fn too_many_bytes_or_no_size_is_an_error() {
        let long = node(b"abcdef", Some("10")).await;
        assert!(long.read_file_part("clip.mp4", 0, 3).await.is_err());
        let sizeless = node(b"abc", None).await;
        assert!(sizeless.read_file_part("clip.mp4", 0, 3).await.is_err());
    }
}
