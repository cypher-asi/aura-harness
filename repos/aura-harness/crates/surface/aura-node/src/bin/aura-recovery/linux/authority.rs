use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[derive(Serialize)]
pub(super) struct Peer {
    pub uid: u32,
    pub pid: i32,
    pub start: u64,
}
impl Peer {
    pub async fn authenticate(&self, socket: &UnixStream) -> Result<()> {
        let cred = socket.peer_cred()?;
        ensure!(cred.uid() == self.uid && cred.pid() == Some(self.pid) && self.pid > 1);
        ensure!(self.start == start(self.pid).await?);
        Ok(())
    }
}

pub(super) async fn start(pid: i32) -> Result<u64> {
    let stat = tokio::fs::read_to_string(format!("/proc/{pid}/stat")).await?;
    // The process name may contain spaces and parentheses. Field 22 is the
    // creation tick, not the accumulated CPU time.
    Ok(stat
        .rsplit_once(')')
        .and_then(|(_, s)| s.split_whitespace().nth(19))
        .context("missing peer start")?
        .parse()?)
}

#[derive(Deserialize, Serialize, Eq, PartialEq, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct Binding {
    pub tenant: String,
    pub node: String,
    pub generation: String,
    pub members: [String; 1],
    pub repository_id: u64,
    pub repository: String,
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
impl Binding {
    pub fn validate(&self, scope: &Scope) -> Result<()> {
        ensure!(
            !self.tenant.trim().is_empty() && !self.node.is_empty() && digest(&self.generation)
        );
        ensure!(
            self.node == scope.node && self.members[0] == scope.member && digest(&scope.member)
        );
        ensure!(self.repository_id > 0 && self.repository.split('/').count() == 2);
        ensure!(self
            .repository
            .split('/')
            .all(|p| !matches!(p, "" | "." | "..")
                && p.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_-.".contains(&c))));
        if let Some(target) = &scope.target {
            ensure!(oid(&target.sha));
            let branch = target
                .reference
                .strip_prefix(&self.prefix())
                .context("wrong namespace")?;
            ensure!(
                !branch.is_empty()
                    && branch.len() <= 1024
                    && branch
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_./-".contains(&c))
            );
        }
        Ok(())
    }
    pub fn prefix(&self) -> String {
        format!("refs/aura/wip/{}/", self.members[0])
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Grant {
    pub binding: Binding,
    pub expires_at: u64,
    pub token: String,
    #[cfg(test)]
    #[serde(skip)]
    pub local: Option<std::path::PathBuf>,
}

pub(super) trait Authority {
    fn binding(&self) -> &Binding;
    async fn grant(&self, op: Operation) -> Result<Grant>;
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    pub endpoint: String,
    secret: String,
    binding: Binding,
}
impl Authority for Config {
    fn binding(&self) -> &Binding {
        &self.binding
    }
    async fn grant(&self, op: Operation) -> Result<Grant> {
        ensure!(digest(&self.secret));
        let endpoint = reqwest::Url::parse(&self.endpoint)?;
        ensure!(
            endpoint.path() == "/v1/cloud/recovery/grant"
                && endpoint.username().is_empty()
                && endpoint.password().is_none()
                && endpoint.query().is_none()
                && endpoint.fragment().is_none()
        );
        let client = reqwest::Client::builder()
            .https_only(true)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(9))
            .build()?;
        let mut response = client
            .post(endpoint)
            .bearer_auth(&self.secret)
            .json(&serde_json::json!({"binding":self.binding,"operation":op}))
            .send()
            .await?;
        ensure!(response.status() == reqwest::StatusCode::OK);
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await? {
            ensure!(chunk.len() <= 16384 - bytes.len());
            bytes.extend_from_slice(&chunk);
        }
        Ok(serde_json::from_slice(&bytes)?)
    }
}
