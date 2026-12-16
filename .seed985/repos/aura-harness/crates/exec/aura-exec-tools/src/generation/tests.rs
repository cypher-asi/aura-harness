use super::*;
use crate::web::test_server::{Reply, Seen, TestServer};
use serde_json::json;

const TOKEN: &str = "zid-access-token";

struct Fixed(Option<&'static str>);

#[async_trait::async_trait]
impl SignIn for Fixed {
    async fn bearer(&self) -> Option<Zeroizing<String>> {
        self.0.map(|token| Zeroizing::new(token.to_string()))
    }
}

fn api(server: &TestServer, token: Option<&'static str>) -> GenerationApi {
    GenerationApi::new(&server.url("/"), Arc::new(Fixed(token))).unwrap()
}

fn sse(events: &[serde_json::Value]) -> Reply {
    let body: String = events.iter().map(|e| format!("data: {e}\n\n")).collect();
    Reply::ok("text/event-stream", body)
}

#[test]
fn arguments_become_the_gateways_bodies() {
    let video = parse_args(
        GenerationKind::Video,
        &json!({"prompt": "A fox at dawn", "aspect_ratio": "9:16", "duration_seconds": 6}),
    )
    .unwrap();
    assert_eq!(
        video.body,
        json!({"prompt": "A fox at dawn", "aspectRatio": "9:16", "resolution": "720p",
               "durationSeconds": 6, "generateAudio": true})
    );
    assert_eq!(video.stem, "a-fox-at-dawn");

    let image = parse_args(
        GenerationKind::Image,
        &json!({"prompt": "Logo", "name": "Brand Mark!"}),
    )
    .unwrap();
    assert_eq!(image.body, json!({"prompt": "Logo", "size": "1024x1024"}));
    assert_eq!(image.stem, "brand-mark");

    let model = parse_args(GenerationKind::Model, &json!({"image": "shots/chair.png"})).unwrap();
    assert_eq!(model.image.as_deref(), Some("shots/chair.png"));
    assert_eq!(model.stem, "model");
}

#[test]
fn bad_arguments_say_what_to_fix() {
    let cases = [
        (GenerationKind::Image, json!({}), "prompt"),
        (
            GenerationKind::Image,
            json!({"prompt": "x", "size": "9x9"}),
            "size",
        ),
        (
            GenerationKind::Video,
            json!({"prompt": "x", "duration_seconds": 60}),
            "duration",
        ),
        (
            GenerationKind::Video,
            json!({"prompt": "x", "aspect_ratio": "4:3"}),
            "aspect_ratio",
        ),
        (GenerationKind::Model, json!({"prompt": "chair"}), "image"),
    ];
    for (kind, args, word) in cases {
        let why = parse_args(kind, &args).unwrap_err();
        assert!(why.contains(word), "{args}: {why}");
    }
}

#[test]
fn stream_frames_say_progress_result_or_failure() {
    let mut buffer = "data: {\"type\":\"progress\",\"percent\":5,\"message\":\"Queued\"}\n\n\
        data: {\"type\":\"completed\",\"video_url\":\"https://s3/x.mp4\"}\r\n\r\npartial"
        .to_string();
    let first = pop_frame(&mut buffer).unwrap();
    assert_eq!(
        parse_frame(GenerationKind::Video, &first),
        Some(StreamEvent::Progress("Queued".into()))
    );
    let second = pop_frame(&mut buffer).unwrap();
    assert_eq!(
        parse_frame(GenerationKind::Video, &second),
        Some(StreamEvent::Completed("https://s3/x.mp4".into()))
    );
    assert_eq!(buffer, "partial");
    assert_eq!(pop_frame(&mut buffer), None);

    let image = r#"data: {"type":"completed","imageUrl":"https://s/a.webp","originalUrl":"https://s/a.png"}"#;
    assert_eq!(
        parse_frame(GenerationKind::Image, image),
        Some(StreamEvent::Completed("https://s/a.png".into()))
    );
    let failed = r#"data: {"type":"error","code":"SUBMIT_FAILED","message":"quota"}"#;
    assert_eq!(
        parse_frame(GenerationKind::Model, failed),
        Some(StreamEvent::Failed {
            code: "SUBMIT_FAILED".into(),
            message: "quota".into()
        })
    );
    assert_eq!(parse_frame(GenerationKind::Image, ": keep-alive"), None);
}

#[test]
fn a_results_format_comes_from_its_url_within_its_kind() {
    use aura_core_types::media::MediaFormat;
    let cases = [
        (
            GenerationKind::Image,
            "https://s3/u/a.webp?sig=1",
            MediaFormat::WebP,
        ),
        (GenerationKind::Image, "https://s3/u/a", MediaFormat::Png),
        (
            GenerationKind::Image,
            "https://s3/u/a.mp4",
            MediaFormat::Png,
        ),
        (
            GenerationKind::Video,
            "https://s3/u/a.mov",
            MediaFormat::QuickTime,
        ),
        (
            GenerationKind::Model,
            "https://s3/u/m.glb",
            MediaFormat::Glb,
        ),
    ];
    for (kind, url, format) in cases {
        assert_eq!(format_of_url(kind, url), format, "{url}");
    }
}

#[tokio::test]
async fn a_generation_streams_to_its_result_signed_in() {
    let server = TestServer::respond(|_: &Seen| {
        sse(&[
            json!({"type": "start"}),
            json!({"type": "progress", "percent": 50, "message": "Rendering"}),
            json!({"type": "completed", "video_url": "https://s3.example/v.mp4"}),
        ])
    })
    .await;
    let args = parse_args(GenerationKind::Video, &json!({"prompt": "Waves"})).unwrap();

    let url = api(&server, Some(TOKEN))
        .generate(&args, None)
        .await
        .unwrap();

    assert_eq!(url, "https://s3.example/v.mp4");
    let seen = &server.requests()[0];
    assert_eq!(seen.path_and_query, "/v1/generate-video/stream");
    assert_eq!(
        seen.header("authorization"),
        Some("Bearer zid-access-token")
    );
    let body: serde_json::Value = serde_json::from_str(&seen.body).unwrap();
    assert_eq!(body["prompt"], "Waves");
}

#[tokio::test]
async fn a_3d_model_sends_its_image() {
    let server = TestServer::respond(|_: &Seen| {
        sse(&[json!({"type": "completed", "glbUrl": "https://s3.example/m.glb"})])
    })
    .await;
    let args = parse_args(GenerationKind::Model, &json!({"image": "https://x/c.png"})).unwrap();
    let image = Some("data:image/png;base64,AAAA".to_string());

    api(&server, Some(TOKEN))
        .generate(&args, image)
        .await
        .unwrap();

    let body: serde_json::Value = serde_json::from_str(&server.requests()[0].body).unwrap();
    assert_eq!(body["imageUrl"], "data:image/png;base64,AAAA");
}

#[tokio::test]
async fn failures_and_refusals_say_why() {
    let args = parse_args(GenerationKind::Image, &json!({"prompt": "x"})).unwrap();
    let failing = TestServer::respond(|_: &Seen| {
        sse(&[json!({"type": "error", "code": "CONTENT_POLICY", "message": "refused"})])
    })
    .await;
    let error = api(&failing, Some(TOKEN))
        .generate(&args, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("CONTENT_POLICY"), "{error}");

    let broke = TestServer::respond(|_: &Seen| sse(&[json!({"type": "start"})])).await;
    let error = api(&broke, Some(TOKEN))
        .generate(&args, None)
        .await
        .unwrap_err();
    assert!(matches!(error, GenerationError::NoResult), "{error}");

    let poor = TestServer::respond(|_: &Seen| {
        let mut reply = Reply::ok(
            "application/json",
            json!({"error": {"code": "INSUFFICIENT_CREDITS", "message": "Top up"}}).to_string(),
        );
        reply.status = 402;
        reply
    })
    .await;
    let error = api(&poor, Some(TOKEN))
        .generate(&args, None)
        .await
        .unwrap_err();
    assert_eq!(
        error.to_string(),
        "aura-gateway refused the generation (HTTP 402): Top up"
    );
}

#[tokio::test]
async fn without_a_sign_in_nothing_is_sent() {
    let server = TestServer::respond(|_: &Seen| sse(&[])).await;
    let args = parse_args(GenerationKind::Image, &json!({"prompt": "x"})).unwrap();
    let error = api(&server, None).generate(&args, None).await.unwrap_err();
    assert!(matches!(error, GenerationError::NotSignedIn));
    assert!(server.requests().is_empty());
}

#[tokio::test]
async fn an_asset_downloads_whole_and_without_the_token() {
    let server =
        TestServer::respond(|_: &Seen| Reply::ok("video/mp4", b"\0\0\0\x18ftypisom".to_vec()))
            .await;
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("generated").join("clip.mp4");

    let bytes = api(&server, Some(TOKEN))
        .download(&server.url("/v.mp4"), &dest)
        .await
        .unwrap();

    assert_eq!(bytes, 12);
    assert_eq!(std::fs::read(&dest).unwrap(), b"\0\0\0\x18ftypisom");
    assert_eq!(server.requests()[0].header("authorization"), None);
    let left: Vec<_> = std::fs::read_dir(dest.parent().unwrap()).unwrap().collect();
    assert_eq!(left.len(), 1, "no partial file left");
}

#[tokio::test]
async fn an_asset_url_that_isnt_https_is_refused() {
    let server = TestServer::respond(|_: &Seen| sse(&[])).await;
    let dir = tempfile::tempdir().unwrap();
    for url in [
        "http://example.com/a.mp4",
        "file:///etc/passwd",
        "not a url",
    ] {
        let error = api(&server, Some(TOKEN))
            .download(url, &dir.path().join("a.mp4"))
            .await
            .unwrap_err();
        assert!(matches!(error, GenerationError::BadAssetUrl), "{url}");
    }
}
