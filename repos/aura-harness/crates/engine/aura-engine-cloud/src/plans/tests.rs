use super::*;
use crate::fake::FakeProvider;
use async_trait::async_trait;
use aura_core_auth::{InferenceCredential, CHATGPT_ACCOUNT_HEADER};

/// Owners' several accounts of a plan: link id and token, in order.
type Several = HashMap<(Owner, ProviderKind), Vec<(String, String)>>;

/// Plans per owner: their current bearer, or an error.
#[derive(Default)]
pub(crate) struct FakeCredentials {
    pub tokens: Mutex<HashMap<(Owner, ProviderKind), Result<String, String>>>,
    pub accounts: Mutex<HashMap<(Owner, ProviderKind), String>>,
    pub several: Mutex<Several>,
}

impl FakeCredentials {
    pub(crate) fn link(&self, owner: &Owner, kind: ProviderKind, token: &str) {
        self.tokens
            .lock()
            .insert((owner.clone(), kind), Ok(token.to_string()));
    }

    /// Link `accounts` (link id, token) of `owner`'s `kind` plan.
    pub(crate) fn link_several(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        accounts: &[(&str, &str)],
    ) {
        let first = accounts.first().map_or("", |(_, token)| token);
        self.link(owner, kind, first);
        let accounts = (accounts.iter())
            .map(|(id, token)| ((*id).to_string(), (*token).to_string()))
            .collect();
        self.several.lock().insert((owner.clone(), kind), accounts);
    }
}

#[async_trait]
impl PlanCredentials for FakeCredentials {
    async fn credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        _margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        match self.tokens.lock().get(&(owner.clone(), kind)).cloned() {
            None => Ok(None),
            Some(Err(err)) => Err(err),
            Some(Ok(bearer)) => Ok(Some(InferenceCredential {
                provider: kind,
                bearer,
                headers: Vec::new(),
                system_preamble: None,
            })),
        }
    }

    fn linked(&self, owner: &Owner) -> Vec<ProviderKind> {
        self.tokens
            .lock()
            .keys()
            .filter(|(o, _)| o == owner)
            .map(|(_, kind)| *kind)
            .collect()
    }

    fn shape(&self, kind: ProviderKind) -> Option<InferenceCredential> {
        let headers = match kind {
            ProviderKind::Claude => vec![("anthropic-beta".into(), "oauth-2025-04-20".into())],
            _ => Vec::new(),
        };
        Some(InferenceCredential {
            provider: kind,
            bearer: String::new(),
            headers,
            system_preamble: (kind == ProviderKind::Claude).then(|| "You are Claude Code".into()),
        })
    }

    fn owner_headers(&self, owner: &Owner, kind: ProviderKind) -> Vec<(String, String)> {
        self.accounts
            .lock()
            .get(&(owner.clone(), kind))
            .map(|id| vec![(CHATGPT_ACCOUNT_HEADER.into(), id.clone())])
            .unwrap_or_default()
    }

    fn accounts(&self, owner: &Owner, kind: ProviderKind) -> Vec<PlanAccount> {
        let several = self.several.lock();
        let accounts = several.get(&(owner.clone(), kind));
        (accounts.into_iter().flatten())
            .map(|(id, _)| PlanAccount {
                id: id.clone(),
                provider: kind,
                label: format!("{id}@x.com"),
                plan: None,
            })
            .collect()
    }

    async fn account_credential(
        &self,
        owner: &Owner,
        kind: ProviderKind,
        account: &str,
        _margin_secs: i64,
    ) -> Result<Option<InferenceCredential>, String> {
        let several = self.several.lock();
        let accounts = several.get(&(owner.clone(), kind));
        let token = (accounts.into_iter().flatten()).find(|(id, _)| id == account);
        Ok(token.map(|(_, bearer)| InferenceCredential {
            provider: kind,
            bearer: bearer.clone(),
            headers: Vec::new(),
            system_preamble: None,
        }))
    }

    fn account_headers(
        &self,
        _owner: &Owner,
        kind: ProviderKind,
        account: &str,
    ) -> Vec<(String, String)> {
        if kind == ProviderKind::Chatgpt {
            vec![(CHATGPT_ACCOUNT_HEADER.into(), format!("acct-{account}"))]
        } else {
            Vec::new()
        }
    }
}

fn alice() -> Owner {
    Owner::Zid {
        user_id: "alice".into(),
    }
}
fn bob() -> Owner {
    Owner::Zid {
        user_id: "bob".into(),
    }
}

fn sync() -> (PlanSync, FakeProvider, Arc<FakeCredentials>) {
    let fake = FakeProvider::new();
    let creds = Arc::new(FakeCredentials::default());
    let sync = PlanSync::new(Arc::new(fake.clone()), creds.clone(), "inst01");
    (sync, fake, creds)
}

#[tokio::test]
async fn an_owner_gets_host_bound_secrets_unlinked_ones_included() {
    let (sync, fake, creds) = sync();
    creds.link(&alice(), ProviderKind::Claude, "sk-ant-alice-1");
    let names = sync.ensure_owner(&alice()).await.expect("ensure");
    assert_eq!(names.len(), 1 + 3 * names::MAX_PLAN_ACCOUNTS);
    assert!(names[3..]
        .iter()
        .all(|name| fake.secret_value(name).as_deref() == Some(UNLINKED)));
    let secrets = fake.secrets();
    assert_eq!(
        fake.secret_value(&names[0]).as_deref(),
        Some("sk-ant-alice-1")
    );
    assert_eq!(fake.secret_value(&names[1]).as_deref(), Some(UNLINKED));
    assert_eq!(fake.secret_value(&names[2]).as_deref(), Some(UNLINKED));
    assert_eq!(secrets[&names[0]].domains, ["api.anthropic.com"]);
    assert_eq!(secrets[&names[1]].domains, ["chatgpt.com"]);
    assert_eq!(secrets[&names[2]].domains, ["openrouter.ai"]);
    assert_eq!(secrets[&names[3]].domains, ["cli-chat-proxy.grok.com"]);
    assert!(secrets.values().all(|s| s.replace_in == ["headers"]));
    let status = sync.status(&alice());
    assert!(status[0].linked && !status[1].linked && !status[2].linked);
    assert!(status[0].synced_ms.is_some());
}

#[tokio::test]
async fn ticks_rotate_only_changed_tokens_of_that_owner() {
    let (sync, fake, creds) = sync();
    creds.link(&alice(), ProviderKind::Claude, "a1");
    creds.link(&bob(), ProviderKind::Claude, "b1");
    let alice_names = sync.ensure_owner(&alice()).await.expect("alice");
    let bob_names = sync.ensure_owner(&bob()).await.expect("bob");
    assert!(
        alice_names.iter().all(|n| !bob_names.contains(n)),
        "names are per owner"
    );
    let before = fake.calls_matching("SetSecret(").len();
    assert!(sync.tick(&[alice(), bob()]).await.is_empty());
    assert_eq!(
        fake.calls_matching("SetSecret(").len(),
        before,
        "nothing changed"
    );
    creds.link(&alice(), ProviderKind::Claude, "a2");
    assert_eq!(
        sync.tick(&[alice(), bob()]).await,
        [alice()],
        "only the owner whose token changed has machines to tell"
    );
    let sets = fake.calls_matching("SetSecret(");
    assert_eq!(sets.len(), before + 1);
    assert!(sets.last().is_some_and(|c| c.contains(&alice_names[0])));
    assert_eq!(fake.secret_value(&alice_names[0]).as_deref(), Some("a2"));
    assert_eq!(fake.secret_value(&bob_names[0]).as_deref(), Some("b1"));
}

#[tokio::test]
async fn a_forced_sync_sets_every_secret_again_but_keeps_a_failing_ones_value() {
    let (sync, fake, creds) = sync();
    creds.link(&alice(), ProviderKind::Claude, "a1");
    creds.link(&alice(), ProviderKind::Chatgpt, "c1");
    let names = sync.ensure_owner(&alice()).await.expect("alice");
    let before = fake.calls_matching("SetSecret(").len();
    creds.tokens.lock().insert(
        (alice(), ProviderKind::Chatgpt),
        Err("sign in again".into()),
    );
    sync.force_sync(&alice()).await.expect("force");
    let sets = fake.calls_matching("SetSecret(");
    assert!(
        sets[before..].iter().any(|c| c.contains(&names[0])),
        "an unchanged token is set again"
    );
    assert_eq!(fake.secret_value(&names[0]).as_deref(), Some("a1"));
    assert_eq!(
        fake.secret_value(&names[1]).as_deref(),
        Some("c1"),
        "a failing credential keeps the value it had"
    );
}

#[tokio::test]
async fn revoking_and_removing_touch_one_owner() {
    let (sync, fake, creds) = sync();
    creds.link(&alice(), ProviderKind::OpenRouter, "sk-or-a");
    creds.link(&bob(), ProviderKind::OpenRouter, "sk-or-b");
    let a = sync.ensure_owner(&alice()).await.expect("alice");
    let b = sync.ensure_owner(&bob()).await.expect("bob");
    sync.revoke(&bob(), ProviderKind::OpenRouter)
        .await
        .expect("revoke");
    assert_eq!(fake.secret_value(&b[2]).as_deref(), Some(UNLINKED));
    assert_eq!(fake.secret_value(&a[2]).as_deref(), Some("sk-or-a"));
    sync.remove_owner(&bob()).await.expect("remove");
    assert!(b.iter().all(|n| fake.secret_value(n).is_none()));
    assert!(a.iter().all(|n| fake.secret_value(n).is_some()));
}

#[tokio::test]
async fn a_failing_link_keeps_the_last_value_and_backs_off_alone() {
    let (sync, fake, creds) = sync();
    creds.link(&alice(), ProviderKind::Chatgpt, "c1");
    let names = sync.ensure_owner(&alice()).await.expect("alice");
    creds.tokens.lock().insert(
        (alice(), ProviderKind::Chatgpt),
        Err("sign in again".into()),
    );
    sync.tick(&[alice()]).await;
    assert_eq!(
        fake.secret_value(&names[1]).as_deref(),
        Some("c1"),
        "a still-valid token stays"
    );
    assert!(sync.status(&alice())[1]
        .error
        .as_deref()
        .is_some_and(|e| e.contains("sign in again")));
}

#[test]
fn templates_carry_headers_and_never_a_token() {
    let (sync, _fake, creds) = sync();
    creds.link(&alice(), ProviderKind::Claude, "sk-ant-secret");
    let templates = sync.templates(&alice());
    assert_eq!(templates.len(), PLAN_KINDS.len());
    assert_eq!(templates[3].provider, "grok");
    assert_eq!(templates[0].provider, "claude");
    assert_eq!(templates[0].headers[0].0, "anthropic-beta");
    assert!(templates[0].system_preamble.is_some());
    assert_eq!(templates[0].env, sync.secret_names(&alice())[0]);
    let json = serde_json::to_string(&templates).expect("json");
    assert!(!json.contains("sk-ant-secret"));
}

#[test]
fn chatgpt_template_carries_the_account_id() {
    let (sync, _fake, creds) = sync();
    creds
        .accounts
        .lock()
        .insert((alice(), ProviderKind::Chatgpt), "acct-1".into());
    let templates = sync.templates(&alice());
    let chatgpt = templates
        .iter()
        .find(|t| t.provider == "chatgpt")
        .expect("chatgpt");
    assert_eq!(
        chatgpt
            .headers
            .iter()
            .find(|(name, _)| name == CHATGPT_ACCOUNT_HEADER)
            .map(|(_, value)| value.as_str()),
        Some("acct-1")
    );
}

#[tokio::test]
async fn each_account_of_a_plan_gets_a_secret_and_a_template_naming_it() {
    let (sync, fake, creds) = sync();
    let accounts = [("link-a", "tok-a"), ("link-b", "tok-b")];
    creds.link_several(&alice(), ProviderKind::Claude, &accounts);
    let secrets = sync.ensure_owner(&alice()).await.expect("ensure");
    let slot = |n| {
        names::plan_slot_secret(
            &names::owner_tag(&alice()),
            "inst01",
            ProviderKind::Claude,
            n,
        )
        .expect("slot")
    };
    assert_eq!(
        slot(0),
        secrets[0],
        "the first keeps the name older nodes know"
    );
    assert_eq!(fake.secret_value(&slot(0)).as_deref(), Some("tok-a"));
    assert_eq!(fake.secret_value(&slot(1)).as_deref(), Some("tok-b"));
    assert_eq!(fake.secret_value(&slot(2)).as_deref(), Some(UNLINKED));
    assert_eq!(fake.secrets()[&slot(1)].domains, ["api.anthropic.com"]);

    let templates = sync.templates(&alice());
    let claude: Vec<_> = templates
        .iter()
        .filter(|t| t.provider == "claude")
        .collect();
    assert_eq!(claude.len(), 2, "a slot no account fills has no template");
    assert_eq!(claude[0].env, slot(0));
    assert_eq!(claude[0].account.as_deref(), Some("link-a"));
    assert_eq!(claude[1].env, slot(1));
    assert_eq!(claude[1].account.as_deref(), Some("link-b"));
    assert_eq!(claude[1].label.as_deref(), Some("link-b@x.com"));
    assert!(templates
        .iter()
        .all(|t| t.provider == "claude" || t.account.is_none()));
    assert!(sync.status(&alice())[0].linked);

    creds.link_several(&alice(), ProviderKind::Claude, &accounts[1..]);
    sync.tick(&[alice()]).await;
    assert_eq!(fake.secret_value(&slot(0)).as_deref(), Some("tok-b"));
    assert_eq!(fake.secret_value(&slot(1)).as_deref(), Some(UNLINKED));
    sync.revoke(&alice(), ProviderKind::Claude)
        .await
        .expect("revoke");
    assert_eq!(fake.secret_value(&slot(0)).as_deref(), Some(UNLINKED));
    assert!(!sync.status(&alice())[0].linked);
}

#[test]
fn each_chatgpt_account_template_carries_its_own_account_id() {
    let (sync, _fake, creds) = sync();
    creds.link_several(
        &alice(),
        ProviderKind::Chatgpt,
        &[("one", "t1"), ("two", "t2")],
    );
    let templates = sync.templates(&alice());
    let ids: Vec<&str> = templates
        .iter()
        .filter(|t| t.provider == "chatgpt")
        .filter_map(|t| {
            t.headers
                .iter()
                .find(|(name, _)| name == CHATGPT_ACCOUNT_HEADER)
        })
        .map(|(_, value)| value.as_str())
        .collect();
    assert_eq!(ids, ["acct-one", "acct-two"]);
}
