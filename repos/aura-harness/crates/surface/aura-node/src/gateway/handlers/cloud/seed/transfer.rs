//! Own the staging path until publication or terminal failure. An HTTP
//! disconnect cannot cancel a write or leave the confirmed offset ambiguous.
use super::super::file_lock::FileLock;
use super::*;
use tempfile::TempDir;

const FAILED: StatusCode = StatusCode::INTERNAL_SERVER_ERROR;
const TIMEOUT: StatusCode = StatusCode::REQUEST_TIMEOUT;

struct Writer<'a> {
    id: &'a Identity,
    progress: &'a Mutex<Progress>,
    deadline: Instant,
    idle: Instant,
    hash: blake3::Hasher,
    offset: u64,
}

pub(super) async fn run(
    cloud: Arc<crate::cloud_node::CloudNode>,
    id: Arc<Identity>,
    dir: PathBuf,
    progress: Arc<Mutex<Progress>>,
    mut attempt: Attempt,
    mut retries: mpsc::Receiver<Attempt>,
    start: Instant,
) {
    let mut writer = Writer {
        id: &id,
        progress: &progress,
        deadline: start + SEED_LIMIT,
        idle: start + SEED_IDLE,
        hash: blake3::Hasher::new(),
        offset: 0,
    };
    let result = writer.transfer(dir, &mut attempt, &mut retries).await;
    // Preserve only the authenticated, fully published session. A reclaim
    // must not authorize resumed writes with a different upload bearer.
    if let (Ok(()), Some(digest)) = (result, id.digest) {
        cloud.recovery_seed.get_or_init(|| {
            serde_json::json!({
                "commit":id.commit,"branch":id.branch,"size":id.size,
                "digest":digest.to_string(),"grant":id.grant.to_string()
            })
        });
    }
    progress.lock().result = Some(result);
    // A lost final response is recoverable via GET.
    let _ = attempt.reply.send(result);
}

const STAGE_PREFIX: &str = ".aura-seed-";
const STAGE_RANDOM_LEN: usize = 6;

struct Stage {
    temp: TempDir,
    // Dropped after temp, including on errors in the publication worker.
    _parent_lock: Option<FileLock>,
}

impl Stage {
    fn path(&self) -> &Path {
        self.temp.path()
    }
}

// Only the managed parent reserves stage names. Lock its stable inode before
// inspecting siblings; a crashed writer releases this lock automatically.
fn lock_and_clean(parent: &Path) -> Result<FileLock> {
    if parent.canonicalize().map_err(|_| FAILED)? != parent {
        return Err(StatusCode::CONFLICT);
    }
    let lock = std::fs::File::open(parent).map_err(|_| FAILED)?;
    let lock = FileLock::try_acquire(lock).map_err(|err| match err {
        std::fs::TryLockError::WouldBlock => StatusCode::LOCKED,
        std::fs::TryLockError::Error(_) => FAILED,
    })?;
    for entry in std::fs::read_dir(parent).map_err(|_| FAILED)? {
        let entry = entry.map_err(|_| FAILED)?;
        let name = entry.file_name();
        if name
            .to_str()
            .and_then(|n| n.strip_prefix(STAGE_PREFIX))
            .is_some_and(|suffix| {
                suffix.len() == STAGE_RANDOM_LEN
                    && suffix.bytes().all(|b| b.is_ascii_alphanumeric())
            })
            && entry.file_type().map_err(|_| FAILED)?.is_dir()
        {
            std::fs::remove_dir_all(entry.path()).map_err(|_| FAILED)?;
        }
    }
    Ok(lock)
}

async fn prepare(dir: PathBuf) -> Result<(PathBuf, Stage)> {
    let dir = super::super::managed_root(dir).await;
    if !fs::symlink_metadata(&dir)
        .await
        .map_err(|_| StatusCode::CONFLICT)?
        .is_dir()
    {
        return Err(StatusCode::CONFLICT);
    }
    let mut entries = fs::read_dir(&dir).await.map_err(|_| StatusCode::CONFLICT)?;
    if entries.next_entry().await.map_err(|_| FAILED)?.is_some() {
        return Err(StatusCode::CONFLICT);
    }
    tokio::task::spawn_blocking(move || {
        let parent = dir.parent().ok_or(StatusCode::CONFLICT)?;
        let parent_lock = (dir == Path::new("/var/lib/aura-workspaces/current"))
            .then(|| lock_and_clean(parent))
            .transpose()?;
        let temp = tempfile::Builder::new()
            .prefix(STAGE_PREFIX)
            .rand_bytes(STAGE_RANDOM_LEN)
            .tempdir_in(parent)
            .map_err(|_| FAILED)?;
        Ok((
            dir,
            Stage {
                temp,
                _parent_lock: parent_lock,
            },
        ))
    })
    .await
    .map_err(|_| FAILED)?
}

impl Writer<'_> {
    fn limit(&self) -> Instant {
        self.idle.min(self.deadline)
    }

    async fn transfer(
        &mut self,
        dir: PathBuf,
        attempt: &mut Attempt,
        retries: &mut mpsc::Receiver<Attempt>,
    ) -> Result<()> {
        let (dir, stage) = timeout_at(self.limit(), prepare(dir))
            .await
            .map_err(|_| TIMEOUT)??;
        let result = self.stage(stage.path(), attempt, retries).await;
        let deadline = self.limit();
        // Unix rename refuses a nonempty destination even if another writer
        // changed it during checkout. Never cancel an in-flight rename.
        tokio::task::spawn_blocking(move || {
            result?;
            if Instant::now() >= deadline {
                return Err(TIMEOUT);
            }
            std::fs::rename(stage.path(), dir).map_err(|_| StatusCode::CONFLICT)
        })
        .await
        .map_err(|_| FAILED)?
    }

    async fn stage(
        &mut self,
        path: &Path,
        attempt: &mut Attempt,
        retries: &mut mpsc::Receiver<Attempt>,
    ) -> Result<()> {
        let mut file = timeout_at(
            self.limit(),
            fs::File::create_new(path.join("aura-seed.bundle")),
        )
        .await
        .map_err(|_| TIMEOUT)?
        .map_err(|_| FAILED)?;
        loop {
            let result = if attempt.offset == self.offset {
                self.receive(&mut file, std::mem::take(&mut attempt.body))
                    .await
            } else {
                Err(StatusCode::LOCKED)
            };
            match result {
                Ok(()) => break,
                Err(status @ (StatusCode::BAD_REQUEST | StatusCode::LOCKED))
                    if self.id.digest.is_some() =>
                {
                    // Wait for the suffix without extending the idle window.
                    let (discard, _) = oneshot::channel();
                    let _ = std::mem::replace(&mut attempt.reply, discard).send(Err(status));
                    *attempt = timeout_at(self.limit(), retries.recv())
                        .await
                        .map_err(|_| TIMEOUT)?
                        .ok_or(FAILED)?;
                }
                Err(status) => return Err(status),
            }
        }
        drop(file);
        if self
            .id
            .digest
            .is_some_and(|digest| digest != self.hash.finalize())
        {
            return Err(StatusCode::UNPROCESSABLE_ENTITY);
        }
        timeout_at(
            self.limit(),
            checkout::checkout(path, &self.id.commit, &self.id.branch),
        )
        .await
        .map_err(|_| TIMEOUT)?
    }

    async fn receive(&mut self, file: &mut fs::File, body: Body) -> Result<()> {
        let mut stream = body.into_data_stream();
        loop {
            if Instant::now() >= self.limit() {
                return Err(TIMEOUT);
            }
            let Some(chunk) = timeout_at(self.limit(), stream.next())
                .await
                .map_err(|_| TIMEOUT)?
            else {
                break;
            };
            let chunk = chunk.map_err(|_| StatusCode::BAD_REQUEST)?;
            if chunk.is_empty() {
                continue;
            }
            if chunk.len() as u64 > self.id.size - self.offset {
                return Err(StatusCode::PAYLOAD_TOO_LARGE);
            }
            timeout_at(self.limit(), async {
                file.write_all(&chunk).await?;
                file.flush().await
            })
            .await
            .map_err(|_| TIMEOUT)?
            .map_err(|_| FAILED)?;
            if Instant::now() >= self.limit() {
                return Err(TIMEOUT);
            }
            self.hash.update(&chunk);
            self.offset += chunk.len() as u64;
            self.progress.lock().offset = self.offset;
            self.idle = Instant::now() + SEED_IDLE;
        }
        if self.offset != self.id.size {
            return Err(StatusCode::BAD_REQUEST);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn cleanup_requires_lock_and_only_removes_stage_directories() {
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().canonicalize().unwrap();
        let lock = lock_and_clean(&parent).unwrap();
        let stage = parent.join(".aura-seed-aBc123");
        let current = parent.join("current");
        let link = parent.join(".aura-seed-abcdef");
        let file = parent.join(".aura-seed-123456");
        let other = parent.join(".aura-seed-backups");
        std::fs::create_dir(&stage).unwrap();
        std::fs::write(stage.join("partial"), b"partial").unwrap();
        std::fs::create_dir(&current).unwrap();
        std::fs::create_dir(&other).unwrap();
        std::fs::write(&file, b"keep").unwrap();
        std::os::unix::fs::symlink(&current, &link).unwrap();

        assert_eq!(lock_and_clean(&parent).unwrap_err(), StatusCode::LOCKED);
        assert!(stage.is_dir());
        drop(lock);
        let _next = lock_and_clean(&parent).unwrap();
        assert!(!stage.exists());
        assert!(current.is_dir() && other.is_dir() && file.is_file() && link.is_symlink());
    }

    #[tokio::test]
    async fn unmanaged_current_does_not_clean_siblings() {
        let tmp = tempfile::tempdir().unwrap();
        let current = tmp.path().join("current");
        let sibling = tmp.path().join(".aura-seed-aBc123");
        std::fs::create_dir(&current).unwrap();
        std::fs::create_dir(&sibling).unwrap();
        let (_, _stage) = prepare(current).await.unwrap();
        assert!(sibling.is_dir());
    }
}
