//! Single-connection worker. PID 1 owns the listener and serializes requests.
//! No errors, Git diagnostics or credentials go back over the grant stream.
#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    use std::{process::ExitCode, time::Duration};
    match tokio::time::timeout(Duration::from_secs(130), linux::run()).await {
        Ok(Ok(())) => ExitCode::SUCCESS,
        _ => ExitCode::FAILURE,
    }
}

#[cfg(not(target_os = "linux"))]
fn main() -> std::process::ExitCode {
    std::process::ExitCode::FAILURE
}
