//! Only the main CI job can publish. Keep its token out of Boxd; the
//! temporary public artifact is untrusted until its signed digest matches.
//! Pending captures are resumable across short-lived Vercel invocations.
mod diagnostics;
mod oidc;

use super::{configured, private, verify, AppState, Error, NewHubVm, VmStatus};
use crate::blob::{BlobStore, Overwrite};
use crate::cloud_hubs::{boxd::BuildSnapshot, Boxd, CloudHubs};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use diagnostics::Failure;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;

// A layout generation owns its head, receipts and pending captures together.
// Publishing the new head last keeps the legacy selection intact during staging.
const CURRENT: Layout = Layout("cloud-images/v2");
const LEGACY: Layout = Layout("cloud-images/v1");

#[derive(Clone, Copy)]
struct Layout(&'static str);

impl Layout {
    fn main(self) -> String {
        format!("{}/main.json", self.0)
    }
    fn receipt(self, sha: &str) -> String {
        format!("{}/builds/{sha}.json", self.0)
    }
    fn pending(self, image: &Image) -> String {
        format!("{}/pending/{}-{}.json", self.0, image.run_id, image.attempt)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::routes) struct Image {
    commit: String,
    build: String,
    sha256: String,
    run_id: String,
    attempt: String,
}

#[derive(Serialize, Deserialize)]
struct Pending {
    receipt: BuildSnapshot,
    instance: String,
}

#[derive(Serialize, Deserialize)]
struct Head {
    run: u64,
    attempt: u64,
    sha256: String,
}

async fn current_head(store: &BlobStore) -> Result<Option<(Layout, Head)>, Error> {
    for layout in [CURRENT, LEGACY] {
        if let Some(head) = read(store, &layout.main()).await? {
            return Ok(Some((layout, head)));
        }
    }
    Ok(None)
}

async fn read<T: serde::de::DeserializeOwned>(
    store: &BlobStore,
    path: &str,
) -> Result<Option<T>, Error> {
    store
        .get(path, 4096)
        .await
        .map_err(|_| Error::NoRelease)?
        .map(|bytes| serde_json::from_slice(&bytes).map_err(|_| Error::NoRelease))
        .transpose()
}

async fn write(
    store: &BlobStore,
    path: &str,
    value: &impl Serialize,
    overwrite: Overwrite,
) -> Result<(), Error> {
    let bytes = serde_json::to_vec(value).map_err(|_| Error::NoRelease)?;
    store
        .put(path, bytes, overwrite)
        .await
        .map_err(|_| Error::NoRelease)
}

pub(in crate::routes) async fn selected(store: &BlobStore) -> Result<BuildSnapshot, Error> {
    let (layout, head) = current_head(store).await?.ok_or(Error::NoRelease)?;
    receipt(store, layout, &head.sha256).await
}

/// Only a promoted current-generation image can seed a new automatic runner.
pub(super) async fn promoted(store: &BlobStore) -> Result<BuildSnapshot, Error> {
    let head: Head = read(store, &CURRENT.main())
        .await?
        .ok_or(Error::NoRelease)?;
    approved(store, &head.sha256).await
}

/// The stored pin, not the moving head, approves this immutable CI capture.
/// Never consult pending builds or the legacy staging namespace.
pub(super) async fn approved(store: &BlobStore, pin: &str) -> Result<BuildSnapshot, Error> {
    receipt(store, CURRENT, pin).await
}

async fn receipt(store: &BlobStore, layout: Layout, pin: &str) -> Result<BuildSnapshot, Error> {
    if !crate::config::is_sha256(pin) {
        return Err(Error::NoRelease);
    }
    let receipt: BuildSnapshot = read(store, &layout.receipt(pin))
        .await?
        .ok_or(Error::NoRelease)?;
    if receipt.sha256 != pin
        || !hex_id(&receipt.build, 16)
        || !hex_id(&receipt.commit, 40)
        || receipt.snapshot.version != 1
        || receipt.snapshot.id.is_empty()
    {
        return Err(Error::NoRelease);
    }
    Ok(receipt)
}

/// The release CI published ([`selected`]), whose first capture boxd can
/// restore now: what cloud hubs and static queue runners are made from,
/// as cloud VM launches are. Every gap is [`Error::NoRelease`].
pub(in crate::routes) async fn published(
    state: &AppState,
    hubs: &CloudHubs,
) -> Result<BuildSnapshot, Error> {
    let store = state.uploads.as_deref().ok_or(Error::NoRelease)?;
    let release = selected(store).await?;
    if !hubs
        .boxd
        .ready(&release.snapshot)
        .await
        .map_err(|_| Error::NoRelease)?
    {
        return Err(Error::NoRelease);
    }
    Ok(release)
}

fn hex_id(value: &str, len: usize) -> bool {
    value.len() == len && value.bytes().all(|b| matches!(b,b'0'..=b'9'|b'a'..=b'f'))
}

pub(in crate::routes) async fn publish(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(image): Json<Image>,
) -> Result<Response, Error> {
    let head = image.head()?;
    oidc::verify(&headers, &image)
        .await
        .inspect_err(|_| tracing::warn!("image publication: identity refused"))?;
    // No diagnostic headers on malformed input or failed authentication.
    Ok(register(&state, &image, &head)
        .await
        .unwrap_or_else(IntoResponse::into_response))
}

async fn register(state: &AppState, image: &Image, head: &Head) -> Result<Response, Failure> {
    let store = state
        .uploads
        .as_deref()
        .ok_or_else(|| Failure::new("uploads", "unconfigured", Error::NoRelease))?;
    let boxd = configured(state)
        .map_err(|e| Failure::new("cloud", "unconfigured", e))?
        .boxd
        .as_ref();
    // CI serializes promotions; a late rerun cannot move main backwards.
    if let Some((_, old)) = current_head(store)
        .await
        .map_err(Failure::storage("head_read"))?
    {
        if (old.run, old.attempt) > (head.run, head.attempt) {
            return Err(Failure::new("head_order", "superseded", Error::Fleet));
        }
    }
    let Some(receipt) = image.promote(store, boxd).await? else {
        return Ok(StatusCode::ACCEPTED.into_response());
    };
    if !image.matches(&receipt) {
        return Err(Failure::new("receipt", "mismatch", Error::NoRelease));
    }
    if !boxd
        .ready(&receipt.snapshot)
        .await
        .map_err(Failure::snapshot("snapshot_ready"))?
    {
        return Err(Failure::new(
            "snapshot_ready",
            "unavailable",
            Error::NoRelease,
        ));
    }
    write(store, &CURRENT.main(), head, Overwrite::Allowed)
        .await
        .map_err(Failure::storage("head_write"))?;
    Ok(private(
        &json!({"build":receipt.build,"commit":receipt.commit,"sha256":receipt.sha256}),
    ))
}

// CI serializes publication. On rerun, check the previous attempt's
// bounded lifetime instead of spending another slot or adopting an orphan.
async fn check_prior_staging(boxd: &dyn Boxd) -> Result<(), Failure> {
    let machines = boxd
        .list(&[])
        .await
        .map_err(Failure::provider("inventory"))?;
    let remaining = machines
        .iter()
        .filter(|vm| vm.name.starts_with("aura-image-"))
        .count();
    tracing::info!(remaining, "image staging inventory before rerun");
    if remaining != 0 {
        return Err(Failure::new("inventory", "occupied", Error::Fleet));
    }
    Ok(())
}

impl Image {
    fn head(&self) -> Result<Head, Error> {
        if !hex_id(&self.commit, 40) || !hex_id(&self.build, 16) || !hex_id(&self.sha256, 64) {
            return Err(Error::Fleet);
        }
        Ok(Head {
            run: self.run_id.parse().map_err(|_| Error::Fleet)?,
            attempt: self.attempt.parse().map_err(|_| Error::Fleet)?,
            sha256: self.sha256.clone(),
        })
    }

    fn matches(&self, receipt: &BuildSnapshot) -> bool {
        self.commit == receipt.commit
            && self.sha256 == receipt.sha256
            && self.build == receipt.build
    }

    async fn promote(
        &self,
        store: &BlobStore,
        boxd: &dyn Boxd,
    ) -> Result<Option<BuildSnapshot>, Failure> {
        let path = CURRENT.receipt(&self.sha256);
        if let Some(receipt) = read(store, &path)
            .await
            .map_err(Failure::storage("receipt_read"))?
        {
            return Ok(Some(receipt));
        }
        let pending = CURRENT.pending(self);
        let Some(job) = read::<Pending>(store, &pending)
            .await
            .map_err(Failure::storage("pending_read"))?
        else {
            if self.attempt != "1" {
                check_prior_staging(boxd).await?;
            }
            let job = self
                .stage(boxd)
                .await
                .inspect_err(|_| tracing::warn!("image publication: staging failed"))?;
            write(store, &pending, &job, Overwrite::Never)
                .await
                .map_err(Failure::storage("pending_write"))?;
            return Ok(None);
        };
        if !self.matches(&job.receipt) {
            return Err(Failure::new("pending", "mismatch", Error::Fleet));
        }
        if !boxd
            .ready(&job.receipt.snapshot)
            .await
            .map_err(Failure::snapshot("capture_ready"))?
        {
            return Ok(None);
        }
        write(store, &path, &job.receipt, Overwrite::Never)
            .await
            .map_err(Failure::storage("receipt_write"))?;
        // A lost response or failed deletion is also covered by the provider timer.
        if boxd.destroy(&job.instance).await.is_err() {
            tracing::warn!("image staging cleanup deferred to timer");
        }
        Ok(Some(job.receipt))
    }

    async fn stage(&self, boxd: &dyn Boxd) -> Result<Pending, Failure> {
        // A retry before the pending record is durable must not allocate a
        // second machine. Never adopt an existing allocation, even on a retry.
        let name = format!("aura-image-{}-{}", self.run_id, self.attempt);
        let slot = NewHubVm {
            name: name.clone(),
            size: "2x8".into(),
            labels: Default::default(),
        };
        let (vm, instance) = match boxd.build_machine(&slot, None).await {
            Ok(made) => made,
            Err(error) => return Err(Failure::allocation(boxd, error).await),
        };
        verify(&vm, &slot).map_err(|e| Failure::new("allocate", "mismatch", e))?;
        for _ in 0..10 {
            let (current, id) = boxd
                .runner_instance(&name)
                .await
                .map_err(Failure::provider("readback"))?;
            verify(&current, &slot).map_err(|e| Failure::new("readback", "mismatch", e))?;
            if id != instance {
                return Err(Failure::new("readback", "mismatch", Error::Fleet));
            }
            if current.status == VmStatus::Running {
                let out = boxd
                    .exec(&id, &self.install(), None, Duration::from_secs(28))
                    .await
                    .map_err(Failure::provider("install"))?;
                if !out.success() {
                    tracing::warn!(exit = out.exit_code, "image install refused");
                    return Err(Failure::new("install", "failed", Error::NoRelease));
                }
                let snapshot = boxd
                    .capture(&id, &name)
                    .await
                    .map_err(Failure::provider("capture"))?;
                let receipt = BuildSnapshot {
                    build: self.build.clone(),
                    commit: self.commit.clone(),
                    sha256: self.sha256.clone(),
                    snapshot,
                };
                return Ok(Pending { receipt, instance });
            }
            tokio::time::sleep(Duration::from_millis(400)).await;
        }
        tracing::warn!("image staging instance did not start");
        Err(Failure::new("startup", "timeout", Error::NoRelease))
    }

    fn install(&self) -> String {
        let tag = format!("aura-image-{}-{}", self.run_id, self.attempt);
        let sha = &self.sha256;
        format!(
            r#"set -eu
umask 077
t=$(mktemp -d)
trap 'rm -rf "$t"' EXIT
curl -q -fsSL --proto '=https' --max-time 20 --max-filesize 536870912 -o "$t/packed" 'https://github.com/cypher-asi/aura-harness/releases/download/{tag}/aura.gz'
(ulimit -f 1048576; gzip -dc "$t/packed" > "$t/aura")
echo '{sha}  '"$t/aura" | sha256sum -c --status
sudo -n install -m 0755 "$t/aura" /usr/local/bin/aura
sudo -n install -d -o "$(id -u)" -m 0700 /var/lib/aura
{GIT_STEP}
curl -q -fsSL --proto '=https' --max-time 20 --max-filesize 67108864 -o "$t/gh.tgz" 'https://github.com/cli/cli/releases/download/v{GH_VERSION}/gh_{GH_VERSION}_linux_amd64.tar.gz'
echo '{GH_SHA256}  '"$t/gh.tgz" | sha256sum -c --status
tar -xzf "$t/gh.tgz" -C "$t" 'gh_{GH_VERSION}_linux_amd64/bin/gh'
sudo -n install -m 0755 "$t/gh_{GH_VERSION}_linux_amd64/bin/gh" /usr/local/bin/gh
/usr/local/bin/gh --version >/dev/null
{WORKSPACE_LAYOUT}
sync"#
        )
    }
}

// Static runners refuse a machine without git or gh (`managed/install.rs`),
// so the image must carry both and is never captured without them.
// GitHub CLI's linux amd64 tarball (the cloud binary is x86_64 only); the
// digest is from the release's `gh_<version>_checksums.txt`. Change both together.
const GH_VERSION: &str = "2.108.0";
const GH_SHA256: &str = "09e70fd99387e52be0194131aafbac111d3404970ccc0a936f77654bba5f691e";

// Ubuntu's signed archive verifies git; an exact version pin would break
// the image whenever noble-updates replaces the package.
const GIT_STEP: &str = r#"if ! command -v git >/dev/null; then
  sudo -n apt-get update -qq
  sudo -n env DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends git
fi
git --version >/dev/null"#;

// Keep the public name fixed under /; only its resolved target is replaceable by the node.
// On a fresh image, accept an absent or empty legacy directory, never adopt existing data.
const WORKSPACE_LAYOUT: &str = r#"if test -e /workspace || test -L /workspace; then
  sudo -n rmdir /workspace
fi
parent=/var/lib/aura-workspaces
sudo -n mkdir -m 0700 "$parent"
sudo -n chown "$(id -u)" "$parent"
mkdir -m 0700 "$parent/current"
sudo -n ln -sT "$parent/current" /workspace"#;

#[cfg(test)]
mod tests;
