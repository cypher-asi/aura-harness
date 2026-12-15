//! [`HttpMover`] against a small HTTP/1.1 server on loopback that
//! answers from a script: failures, expired links and stalls.

use super::*;
use crate::render_network::transfer::run::{run_download, run_upload, TransferError};
use crate::render_network::transfer::{OutputFile, UploadPlan};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

/// One scripted answer.
#[derive(Clone)]
enum Reply {
    /// This status, no body
    Status(u16),
    /// 200 with an ETag
    Etag(&'static str),
    /// 200 with this body
    Body(Vec<u8>),
    /// Headers promising `len` bytes, a few of them, then nothing
    Stall(usize),
}

/// What the server saw: method, path and body length.
type Seen = Arc<Mutex<Vec<(String, String, usize)>>>;

struct Server {
    base: String,
    seen: Seen,
}

async fn serve(replies: Vec<Reply>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let replies = Arc::new(Mutex::new(VecDeque::from(replies)));
    let seen: Seen = Arc::default();
    let (replies2, seen2) = (Arc::clone(&replies), Arc::clone(&seen));
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let (replies, seen) = (Arc::clone(&replies2), Arc::clone(&seen2));
            tokio::spawn(connection(stream, replies, seen));
        }
    });
    Server { base, seen }
}

async fn connection(stream: TcpStream, replies: Arc<Mutex<VecDeque<Reply>>>, seen: Seen) {
    let mut stream = BufReader::new(stream);
    while let Some(request) = read_request(&mut stream).await {
        seen.lock().unwrap().push(request);
        let reply = replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Reply::Status(404));
        write_reply(stream.get_mut(), reply).await;
    }
}

/// One request's method, path and body length; `None` once the client
/// closes.
async fn read_request(stream: &mut BufReader<TcpStream>) -> Option<(String, String, usize)> {
    let mut line = String::new();
    if stream.read_line(&mut line).await.unwrap_or(0) == 0 {
        return None;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_string();
    let path = parts.next().unwrap_or("").to_string();
    let mut length = 0usize;
    loop {
        let mut header = String::new();
        stream.read_line(&mut header).await.unwrap();
        if header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap();
            }
        }
    }
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).await.unwrap();
    Some((method, path, length))
}

async fn write_reply(out: &mut TcpStream, reply: Reply) {
    let (head, body) = match reply {
        Reply::Status(status) => (
            format!("HTTP/1.1 {status} X\r\ncontent-length: 0\r\n\r\n"),
            Vec::new(),
        ),
        Reply::Etag(etag) => (
            format!("HTTP/1.1 200 OK\r\netag: {etag}\r\ncontent-length: 0\r\n\r\n"),
            Vec::new(),
        ),
        Reply::Body(bytes) => (
            format!("HTTP/1.1 200 OK\r\ncontent-length: {}\r\n\r\n", bytes.len()),
            bytes,
        ),
        Reply::Stall(len) => {
            let head = format!("HTTP/1.1 200 OK\r\ncontent-length: {len}\r\n\r\nabc");
            out.write_all(head.as_bytes()).await.unwrap();
            out.flush().await.unwrap();
            std::future::pending::<()>().await;
            return;
        }
    };
    out.write_all(head.as_bytes()).await.unwrap();
    out.write_all(&body).await.unwrap();
    out.flush().await.unwrap();
}

fn times() -> TransferTimes {
    TransferTimes {
        chunk: Duration::from_secs(5),
        retries: 3,
        backoff: Duration::from_millis(1),
        file: Duration::from_secs(5),
        stall: Duration::from_millis(200),
    }
}

fn plan(base: &str, size: u64, part: u64) -> UploadPlan {
    let mut parts = Vec::new();
    let mut offset = 0;
    while offset < size {
        let len = part.min(size - offset);
        let number = u32::try_from(parts.len() + 1).unwrap();
        parts.push(UploadPart {
            number,
            url: format!("{base}/up/part-{number}?X-Signature=secret-sig"),
            offset,
            len,
        });
        offset += len;
    }
    UploadPlan {
        upload_id: "up-1".to_string(),
        parts,
    }
}

fn output(base: &str, name: &str, size: Option<u64>) -> OutputFile {
    OutputFile {
        name: name.to_string(),
        size,
        url: format!("{base}/out/{name}?X-Signature=secret-sig"),
        frame: Some(1),
        approved: true,
    }
}

#[tokio::test]
async fn an_upload_retries_server_errors_and_keeps_each_receipt() {
    let server = serve(vec![
        Reply::Status(500),
        Reply::Status(503),
        Reply::Etag("\"e1\""),
        Reply::Etag("\"e2\""),
    ])
    .await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("shot.zip");
    std::fs::write(&file, vec![7u8; 10]).unwrap();
    let progress = Progress::default();
    let mover = HttpMover::default();
    let receipts = run_upload(
        &mover,
        &file,
        &plan(&server.base, 10, 6),
        &times(),
        &progress,
    )
    .await
    .unwrap();
    let etags: Vec<&str> = receipts.iter().map(|r| r.etag.as_str()).collect();
    assert_eq!(etags, ["\"e1\"", "\"e2\""]);
    assert_eq!((progress.bytes(), progress.files()), (10, 2));
    let seen = server.seen.lock().unwrap();
    let lengths: Vec<usize> = seen.iter().map(|(_, _, len)| *len).collect();
    assert_eq!(lengths, [6, 6, 6, 4], "two retries of part 1, then part 2");
    assert!(seen.iter().all(|(method, _, _)| method == "PUT"));
}

#[tokio::test]
async fn an_expired_link_is_not_retried_and_retries_run_out() {
    let server = serve(vec![Reply::Status(403)]).await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("shot.zip");
    std::fs::write(&file, b"zip").unwrap();
    let mover = HttpMover::default();
    let error = run_upload(
        &mover,
        &file,
        &plan(&server.base, 3, 3),
        &times(),
        &Progress::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(
        error,
        TransferError::Move {
            tries: 1,
            source: MoveError::Expired { status: 403 },
            ..
        }
    ));
    assert!(error.to_string().contains("expired"), "{error}");
    assert!(!error.to_string().contains("secret-sig"), "{error}");

    let failing = serve(vec![Reply::Status(500); 4]).await;
    let error = run_upload(
        &mover,
        &file,
        &plan(&failing.base, 3, 3),
        &times(),
        &Progress::default(),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("after 4 tries"), "{error}");
}

#[tokio::test]
async fn a_part_without_a_receipt_fails() {
    let server = serve(vec![Reply::Status(200)]).await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("shot.zip");
    std::fs::write(&file, b"zip").unwrap();
    let error = run_upload(
        &HttpMover::default(),
        &file,
        &plan(&server.base, 3, 3),
        &times(),
        &Progress::default(),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("no receipt"), "{error}");
}

#[tokio::test]
async fn a_download_writes_whole_files_and_skips_ones_already_there() {
    let server = serve(vec![Reply::Body(b"frame-two".to_vec())]).await;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("f1.png"), b"frame-one").unwrap();
    let files = [
        output(&server.base, "f1.png", Some(9)),
        output(&server.base, "f2.png", Some(9)),
    ];
    let progress = Progress::default();
    let summary = run_download(
        &HttpMover::default(),
        dir.path(),
        &files,
        100,
        &times(),
        &progress,
    )
    .await
    .unwrap();
    assert_eq!(
        (summary.downloaded, summary.skipped, summary.bytes),
        (1, 1, 9)
    );
    assert_eq!(
        std::fs::read(dir.path().join("f2.png")).unwrap(),
        b"frame-two"
    );
    assert!(!part_path(&dir.path().join("f2.png")).exists());
    assert_eq!(server.seen.lock().unwrap().len(), 1, "f1 was not fetched");
}

#[tokio::test]
async fn a_stalled_download_fails_and_leaves_no_partial_frame() {
    // A stall is not tried again: it fails the transfer at once.
    let server = serve(vec![Reply::Stall(100)]).await;
    let dir = tempfile::tempdir().unwrap();
    let files = [output(&server.base, "f1.png", None)];
    let progress = Progress::default();
    let error = run_download(
        &HttpMover::default(),
        dir.path(),
        &files,
        1000,
        &times(),
        &progress,
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("stalled"), "{error}");
    assert!(!dir.path().join("f1.png").exists());
    assert!(!part_path(&dir.path().join("f1.png")).exists());
    assert_eq!(
        progress.bytes(),
        0,
        "bytes of the failed attempt are taken back"
    );
}

#[tokio::test]
async fn a_download_stops_at_its_byte_cap() {
    let server = serve(vec![Reply::Body(vec![1u8; 50])]).await;
    let dir = tempfile::tempdir().unwrap();
    let files = [output(&server.base, "f1.exr", None)];
    let error = run_download(
        &HttpMover::default(),
        dir.path(),
        &files,
        10,
        &times(),
        &Progress::default(),
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("passed 10 bytes"), "{error}");

    let known = [output(&server.base, "f2.exr", Some(50))];
    let error = run_download(
        &HttpMover::default(),
        dir.path(),
        &known,
        10,
        &times(),
        &Progress::default(),
    )
    .await
    .unwrap_err();
    assert!(
        matches!(error, TransferError::Limit { limit: 10, done: 0 }),
        "{error}"
    );
}

#[test]
fn only_server_and_network_failures_are_retried() {
    assert!(MoveError::from_status(502).is_retryable());
    assert!(MoveError::Network("reset".to_string()).is_retryable());
    assert!(MoveError::TimedOut { secs: 1 }.is_retryable());
    for status in [400, 401, 403, 404] {
        assert!(!MoveError::from_status(status).is_retryable(), "{status}");
    }
    assert_eq!(
        MoveError::from_status(403),
        MoveError::Expired { status: 403 }
    );
    assert!(!MoveError::Stalled { secs: 1 }.is_retryable());
}
