use super::Host;
use std::{
    path::{Path, PathBuf},
    sync::{mpsc, OnceLock},
};
pub(super) struct Pending {
    agent: String,
    result: mpsc::Receiver<Result<Vec<PathBuf>, String>>,
}
impl Host {
    pub(super) fn pick_files(&mut self) {
        if self.picker.is_some() {
            return;
        }
        let (send, result) = mpsc::channel();
        self.picker = Some(Pending {
            agent: self.app.agent.clone(),
            result,
        });
        std::thread::spawn(move || {
            static RUNTIME: OnceLock<Result<tokio::runtime::Runtime, String>> = OnceLock::new();
            let rt = RUNTIME.get_or_init(|| {
                tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(1)
                    .enable_all()
                    .build()
                    .map_err(|e| e.to_string())
            });
            let paths = rt.as_ref().map_err(Clone::clone).map(|rt| {
                rt.block_on(async {
                    rfd::AsyncFileDialog::new()
                        .set_title("Attach files")
                        .pick_files()
                        .await
                        .unwrap_or_default()
                        .into_iter()
                        .map(|f| f.path().to_owned())
                        .collect()
                })
            });
            let _ = send.send(paths);
        });
    }
    pub(super) fn poll_picker(&mut self) -> bool {
        let Some(p) = &self.picker else { return false };
        let files = match p.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err("The file picker closed unexpectedly.".into())
            }
        };
        let same = self.app.agent == p.agent && self.app.signed_in;
        self.picker = None;
        if same {
            match files {
                Ok(paths) => {
                    for path in paths {
                        self.attach_path(&path);
                    }
                }
                Err(e) => self.app.notice = e,
            }
        }
        true
    }
    pub(super) fn attach_path(&mut self, path: &Path) {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("File");
        let mime = match path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "png" => "image/png",
            "jpeg" | "jpg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            _ => "application/octet-stream",
        };
        match path.metadata() {
            Ok(m) if m.len() <= 10 * 1024 * 1024 => match std::fs::read(path) {
                Ok(bytes) => self.app.attach(name, mime, &bytes),
                Err(e) => self.app.notice = e.to_string(),
            },
            _ => self.app.notice = "Could not attach this file (10 MiB maximum).".into(),
        }
    }
}
pub(super) fn open_link(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(target_os = "windows")]
    let program = "explorer.exe";
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let program = "xdg-open";
    std::process::Command::new(program)
        .arg(url)
        .spawn()
        .map(|_| ())
}
