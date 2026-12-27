//! One launch, no reclaim. Never send a GitHub token to the guest or a
//! node bearer to the device. The Boxd proxy rotates the backing value.
//! A pool runner downloads its build from a private holder onto its
//! reviewed toolchain snapshot; a static-roster runner is restored from
//! the release CI published and downloads nothing.
use super::super::bootstrap;
use super::super::channel::Source;
use super::{verify, Error, Reason, Selection, TokenAccess, TokenAsk, VmStatus, RECEIPT};
use crate::cloud_hubs::{boxd::Capture, scripts};
use serde_json::json;
use std::time::Duration;

// Bound the initial enrollment; a new release requires a distinct slot.
const LIFETIME: u64 = 7 * 24 * 60 * 60;

/// How a fresh allocation gets its build.
enum Fetch<'a> {
    /// From a holder, with its capability, onto a toolchain snapshot.
    Download {
        url: String,
        capability: &'a str,
        snapshot: &'a str,
    },
    /// Restored with the binary already in place.
    Restore(&'a Capture),
}

impl Fetch<'_> {
    fn snapshot(&self) -> &str {
        match self {
            Self::Download { snapshot, .. } => snapshot,
            Self::Restore(capture) => &capture.id,
        }
    }
}

impl Selection<'_> {
    fn secret(&self) -> String {
        let hash = blake3::hash(
            format!(
                "queue-v1:{}:{}:{}",
                self.tenant, self.slot.name, self.request.repository_id
            )
            .as_bytes(),
        )
        .to_hex();
        format!("AURA_GHQ_{}_{}", &hash[..6], &hash[6..14]).to_ascii_uppercase()
    }

    pub(super) async fn rotate(&self) -> Result<(), Error> {
        let ask = TokenAsk {
            repo: self.request.repository.clone(),
            repository_id: Some(self.request.repository_id),
            access: TokenAccess::Land,
        };
        let token = self
            .github
            .token(&self.link, &ask)
            .await
            .map_err(|_| Error::Managed(Reason::GithubAccess))?;
        if !token.statuses
            || token.repository_id != self.request.repository_id
            || !token.full_name.eq_ignore_ascii_case(&ask.repo)
            || token.expires_at_ms <= (aura_zauth::unix_now() + 1800) * 1000
        {
            return Err(Error::Managed(Reason::GithubAccess));
        }
        if let Some(reservation) = &self.reservation {
            if !reservation.bound() {
                // Only a fresh allocation, which has a source, binds.
                self.release
                    .source
                    .as_ref()
                    .ok_or(Error::Managed(Reason::Release))?;
                reservation
                    .bind(&self.request, &self.slot.name, &self.release)
                    .await
                    .map_err(|e| Reason::Binding.classify(e))?;
            }
        }
        self.hubs
            .boxd
            .set_runner_secret(&self.secret(), &token.token)
            .await
            .map_err(|_| Error::Managed(Reason::Rotation))
    }

    pub(super) async fn install(&self) -> Result<(), Error> {
        let origin = self.hubs.api_origin.trim_end_matches('/');
        if !origin.strip_prefix("https://").is_some_and(|host| {
            !host.is_empty()
                && host
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
        }) {
            return Err(Error::Fleet);
        }
        let fetch = self
            .fetch()
            .await
            .map_err(|e| Reason::Release.classify(e))?;
        let app = self
            .github
            .app()
            .await
            .map_err(|_| Error::Managed(Reason::GithubConfig))?;
        let login = format!("{}[bot]", app.slug);
        let email = app
            .bot_id
            .map(|bot| format!("{bot}+{login}@users.noreply.github.com"));
        let remote = format!("https://github.com/{}.git", self.request.repository);
        let id = self
            .allocate(&fetch)
            .await
            .map_err(|e| Reason::Instance.classify(e))?;
        self.start(&id, &fetch).await?;
        let git = json!({"branch":self.request.target,"remote_url":remote,"env":self.secret(),
            "author_name":login,"author_email":email});
        let signed = self.claim(&id, git).await?;
        self.schedule(&id, origin, &remote, signed).await
    }

    async fn fetch(&self) -> Result<Fetch<'_>, Error> {
        match self.release.source.as_ref().ok_or(Error::Fleet)? {
            Source::Holder(source) => {
                let holder = self
                    .hubs
                    .boxd
                    .get(&source.holder)
                    .await
                    .map_err(|_| Error::Fleet)?
                    .filter(|vm| {
                        vm.name == source.holder
                            && vm.is_build_holder()
                            && vm.status == VmStatus::Running
                    })
                    .ok_or(Error::Fleet)?;
                let snapshot = self
                    .slot
                    .labels
                    .get("aura.snapshot")
                    .filter(|s| !s.trim().is_empty())
                    .ok_or(Error::Fleet)?;
                Ok(Fetch::Download {
                    url: scripts::packed_url(bootstrap::domain(&holder)?, &self.release.build),
                    capability: &source.capability,
                    snapshot,
                })
            }
            Source::Image(capture) => {
                self.restorable(capture).await?;
                Ok(Fetch::Restore(capture))
            }
        }
    }

    /// Boxd resolves a capture ID to its latest version: require the
    /// published first version before and after the restore.
    async fn restorable(&self, capture: &Capture) -> Result<(), Error> {
        match self.hubs.boxd.ready(capture).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(Error::Managed(Reason::SnapshotNotReady)),
            Err(error) => Err(boxd_failure(&error, Reason::SnapshotCheck)),
        }
    }

    async fn allocate(&self, fetch: &Fetch<'_>) -> Result<String, Error> {
        let boxd = &self.hubs.boxd;
        self.rotate().await?;
        let (made, id) = boxd
            .create_runner(&self.slot, &self.secret(), fetch.snapshot())
            .await
            .map_err(|error| boxd_failure(&error, Reason::Allocation))?;
        verify(&made, &self.slot)?;
        if id.is_empty() || id == made.name {
            return Err(Error::Fleet);
        }
        for attempt in 0..=8 {
            let (vm, current) = boxd
                .runner_instance(&made.name)
                .await
                .map_err(|_| Error::Fleet)?;
            verify(&vm, &self.slot)?;
            if current != id {
                return Err(Error::Fleet);
            }
            if vm.status == VmStatus::Running {
                break;
            }
            if attempt == 8 || vm.status != VmStatus::Starting {
                return Err(Error::Managed(Reason::Startup));
            }
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
        if let Fetch::Restore(capture) = fetch {
            self.restorable(capture).await?;
        }
        Ok(id)
    }

    async fn start(&self, id: &str, fetch: &Fetch<'_>) -> Result<(), Error> {
        let env = json!({"name":self.slot.name,"instance_id":id,"repository":self.request.repository,
            "repository_id":self.request.repository_id,"target":self.request.target,"build":self.release.build});
        // Keep all provider data out of shell syntax. No pre-existing
        // process, checkout or saved queue is eligible as a base.
        // Single-quoted systemd EnvironmentFile value, not shell input.
        let identity = env.to_string().replace('\'', "\\u0027");
        let mut stdin = format!("AURA_MANAGED_RUNNER='{identity}'\n").into_bytes();
        let sha = &self.release.sha256;
        let node = match fetch {
            Fetch::Download {
                url, capability, ..
            } => {
                stdin.extend(scripts::capability_stdin(capability));
                bootstrap::install_node(url, sha, bootstrap::NodeRole::Runner)
            }
            Fetch::Restore(_) => bootstrap::restored_node(sha, bootstrap::NodeRole::Runner),
        };
        let start = format!(
            "set -eu; test ! -e /var/lib/aura/node.sock; test ! -e /workspace/queue; \
             test ! -e /var/lib/aura/merge-queue-runner.json; \
             command -v gh >/dev/null; command -v git >/dev/null; \
             IFS= read -r AURA_MANAGED_RUNNER; umask 077; \
             identity=$(mktemp); printf '%s\\n' \"$AURA_MANAGED_RUNNER\" > \"$identity\"; \
             sudo -n install -m 0600 \"$identity\" /etc/aura-runner.env; rm -f \"$identity\"; \n{node}"
        );
        self.exec(id, &start, Some(stdin), 34).await?;
        Ok(())
    }

    async fn claim(&self, id: &str, git: serde_json::Value) -> Result<String, Error> {
        let node_token = bootstrap::token()?;
        let claim = json!({"node_id":self.slot.name,"node_token":node_token,"mesh_token":bootstrap::token()?,
            "role":"runner","expires_in_secs":LIFETIME,"git":git});
        let out = self
            .exec(
                id,
                "AURA_DATA_DIR=/var/lib/aura /usr/local/bin/aura node claim --stdin",
                Some(claim.to_string().into_bytes()),
                6,
            )
            .await?;
        bootstrap::checked(&out, &self.slot.name, &self.release.build)?;
        self.exec(
            id,
            "umask 077; cat > /var/lib/aura/runner.header",
            Some(scripts::capability_stdin(&node_token)),
            4,
        )
        .await?;
        let answer = self.dispatch(id, json!({"action":"probe"}), None).await?;
        let process = answer["process_id"]
            .as_str()
            .ok_or(Error::Managed(Reason::Dispatch))?;
        let receipt = self.receipt(id, process, aura_zauth::unix_now() + LIFETIME);
        self.github
            .sealer
            .seal(RECEIPT, &receipt)
            .map_err(|_| Error::Managed(Reason::Receipt))
    }

    async fn schedule(
        &self,
        id: &str,
        origin: &str,
        remote: &str,
        signed: String,
    ) -> Result<(), Error> {
        let target = &self.request.target;
        // A large clone can outlive the HTTP request. The stage call
        // refuses until the atomic rename publishes the complete checkout.
        // Both interpolated values passed Request::validate.
        let clone = format!(
            r#"set -eu
umask 077
mkdir /workspace/queue
cat > /var/lib/aura/runner.receipt
sudo -n systemd-run --quiet --uid="$(id -u)" --unit=aura-queue-renew --on-active=20m --on-unit-active=20m \
  /usr/bin/curl -q -fsS --max-time 45 --data-binary @/var/lib/aura/runner.receipt \
  '{origin}/v1/cloud/fleet/runner/renew'
sudo -n systemd-run --quiet --collect --uid="$(id -u)" --setenv="HOME=$HOME" --unit=aura-queue-clone \
  /bin/sh -ec 'export GIT_TERMINAL_PROMPT=0; cd /workspace/queue
  git clone --branch "{target}" -- "{remote}" incoming
  git -C incoming rev-parse --verify "refs/remotes/origin/{target}^{{commit}}" >/dev/null
  git -C incoming config aura.target "{target}"
  mv incoming repo'
"#
        );
        self.exec(id, &clone, Some(signed.into_bytes()), 5).await?;
        Ok(())
    }
}

fn boxd_failure(error: &crate::cloud_hubs::BoxdError, fallback: Reason) -> Error {
    match error {
        crate::cloud_hubs::BoxdError::PermissionDenied { .. } => {
            Error::Managed(Reason::BoxdPermission)
        }
        _ => Error::Managed(fallback),
    }
}
