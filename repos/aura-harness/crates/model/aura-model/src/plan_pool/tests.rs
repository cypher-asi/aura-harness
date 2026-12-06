use std::collections::HashMap;
use std::sync::Mutex;

use aura_core_auth::{AuthError, InferenceCredential};

use super::*;
use crate::{Message, MockProvider, ModelRequestKind, RetryObserver};

pub(super) const NOW: u64 = 1_000_000;
const OPUS: &str = "claude/claude-opus-4-7";

/// How an account answers a call.
#[derive(Clone, Copy)]
enum Answer {
    /// Serves it, its 5h window `used` after it.
    Serve(f64),
    /// Refuses it for the limit of a window, back at a time.
    Limit(&'static str, u64),
    /// Refuses its sign-in with a status.
    Refuse(u16),
    /// Fails it for the call's own reasons.
    Fail,
}

/// A plan answering each call as the account that signed it would.
#[derive(Default)]
struct Script {
    answers: Mutex<HashMap<String, Answer>>,
    calls: Mutex<Vec<String>>,
}

impl Script {
    fn new(answers: &[(&str, Answer)]) -> Arc<Self> {
        let script = Self::default();
        for (id, answer) in answers {
            script
                .answers
                .lock()
                .unwrap()
                .insert((*id).to_string(), *answer);
        }
        Arc::new(script)
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

#[async_trait]
impl ModelProvider for Script {
    fn name(&self) -> &'static str {
        "anthropic"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        let token = request.auth_token.clone().unwrap_or_default();
        let id = token.trim_start_matches("token-").to_string();
        self.calls.lock().unwrap().push(id.clone());
        let answer = self.answers.lock().unwrap().get(&id).copied();
        match answer.unwrap_or(Answer::Serve(0.1)) {
            Answer::Serve(used) => {
                MockProvider::simple_response(format!("from {id}"))
                    .with_plan_usage(vec![reading(used)])
                    .complete(request)
                    .await
            }
            Answer::Limit(window, resets_at) => {
                Err(ReasonerError::LimitReached(Box::new(LimitReached {
                    plan: Some(Plan::Claude),
                    status: 429,
                    window: Some(window.to_string()),
                    resets_at: Some(resets_at),
                    wait: None,
                    message: "limit reached".into(),
                    request_id: None,
                    extra_usage: None,
                    account: None,
                })))
            }
            Answer::Refuse(status) => Err(ReasonerError::Api {
                status,
                message: "invalid token".into(),
            }),
            Answer::Fail => Err(ReasonerError::Api {
                status: 400,
                message: "bad request".into(),
            }),
        }
    }

    async fn health_check(&self) -> bool {
        true
    }
}

fn reading(used: f64) -> PlanUsage {
    PlanUsage {
        plan: Plan::Claude,
        account: None,
        window: "5h".into(),
        used,
        resets_at: None,
    }
}

/// The accounts linked to the plan.
#[derive(Default)]
struct Linked {
    accounts: Vec<PlanAccount>,
    /// Accounts that cannot sign a call.
    signed_out: Vec<String>,
    /// Each refusal: the account and the bearer it was sent with.
    refused: Mutex<Vec<String>>,
}

#[async_trait]
impl CredentialResolver for Linked {
    async fn inference_credential(
        &self,
        provider: ProviderKind,
    ) -> Result<InferenceCredential, AuthError> {
        Ok(credential(provider, "legacy"))
    }

    async fn accounts(&self, _provider: ProviderKind) -> Vec<PlanAccount> {
        self.accounts.clone()
    }

    async fn account_credential(
        &self,
        provider: ProviderKind,
        account: &str,
    ) -> Result<InferenceCredential, AuthError> {
        if self.signed_out.iter().any(|id| id == account) {
            return Err(AuthError::ReauthRequired("sign in again".into()));
        }
        Ok(credential(provider, account))
    }

    fn refused(&self, account: &str, bearer: &str) {
        self.refused
            .lock()
            .unwrap()
            .push(format!("{account} {bearer}"));
    }
}

pub(super) fn credential(provider: ProviderKind, id: &str) -> InferenceCredential {
    InferenceCredential {
        provider,
        bearer: format!("token-{id}"),
        headers: Vec::new(),
        system_preamble: None,
    }
}

pub(super) fn account(id: &str) -> PlanAccount {
    PlanAccount {
        id: id.to_string(),
        provider: ProviderKind::Claude,
        label: format!("{id}@x.com"),
        plan: None,
    }
}

struct Setup {
    pool: PlanPool,
    script: Arc<Script>,
    linked: Arc<Linked>,
    book: Arc<PlanBook>,
}

fn setup(ids: &[&str], answers: &[(&str, Answer)]) -> Setup {
    with_linked(
        Linked {
            accounts: ids.iter().map(|id| account(id)).collect(),
            ..Linked::default()
        },
        answers,
    )
}

fn with_linked(linked: Linked, answers: &[(&str, Answer)]) -> Setup {
    let script = Script::new(answers);
    let linked = Arc::new(linked);
    let book = Arc::new(PlanBook::in_memory());
    let pool = PlanPool::new(
        ProviderKind::Claude,
        script.clone(),
        linked.clone(),
        book.clone(),
    )
    .with_clock(|| NOW);
    Setup {
        pool,
        script,
        linked,
        book,
    }
}

pub(super) fn request(conversation: Option<&str>) -> ModelRequest {
    let mut request = ModelRequest::builder(OPUS, "system")
        .message(Message::user("hi"))
        .request_kind(ModelRequestKind::Chat)
        .try_build()
        .expect("valid request");
    request.plan_affinity = conversation.map(str::to_string);
    request
}

/// Run `pool.complete(request)`: what it answered, and the switches it
/// told of.
pub(super) async fn complete(
    pool: &PlanPool,
    request: ModelRequest,
) -> (Result<String, ReasonerError>, Vec<PlanSwitchNotice>) {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    let observer: RetryObserver = Arc::new(move |info: RetryInfo| {
        sink.lock().unwrap().extend(info.plan_switch);
    });
    let result = crate::DEBUG_RETRY_OBSERVER
        .scope(observer, pool.complete(request))
        .await;
    let notices = seen.lock().unwrap().clone();
    (result.map(|r| r.message.text_content()), notices)
}

#[tokio::test]
async fn a_call_goes_to_the_account_with_the_most_left() {
    let s = setup(&["a", "b"], &[]);
    s.book.observe("a", &[reading(0.7)], NOW);
    s.book.observe("b", &[reading(0.2)], NOW);
    let (answer, notices) = complete(&s.pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from b");
    assert_eq!(s.script.calls(), ["b"]);
    assert!(notices.is_empty());
}

#[tokio::test]
async fn readings_are_kept_under_the_account_that_served() {
    let s = setup(&["a", "b"], &[("a", Answer::Serve(0.4))]);
    let response = s.pool.complete(request(None)).await.unwrap();
    let usage = &response.trace.plan_usage;
    assert_eq!(usage[0].account.as_deref(), Some("a@x.com"));
    assert_eq!(s.book.status("a").unwrap().windows[0].used, 0.4);
    assert!(s.book.status("b").is_none());
}

#[tokio::test]
async fn a_streamed_call_names_its_account_on_its_readings() {
    let s = setup(
        &["a", "b"],
        &[
            ("a", Answer::Limit("5h", NOW + 600)),
            ("b", Answer::Serve(0.3)),
        ],
    );
    let mut stream = s.pool.complete_streaming(request(None)).await.unwrap();
    let Some(Ok(StreamEvent::HttpMeta { plan_usage, .. })) = stream.next().await else {
        panic!("the stream opens with its headers");
    };
    assert_eq!(plan_usage[0].account.as_deref(), Some("b@x.com"));
    assert_eq!(s.book.status("b").unwrap().windows[0].used, 0.3);
}

#[tokio::test]
async fn an_account_at_its_limit_hands_the_call_on_and_says_so() {
    let s = setup(&["a", "b"], &[("a", Answer::Limit("7d", NOW + 9_000))]);
    let (answer, notices) = complete(&s.pool, request(Some("chat"))).await;
    assert_eq!(answer.unwrap(), "from b");
    let [notice] = notices.as_slice() else {
        panic!("one switch: {notices:?}");
    };
    assert_eq!(notice.from, "a@x.com");
    assert_eq!(notice.to, "b@x.com");
    assert_eq!(notice.reason, SwitchReason::Limit);
    assert_eq!(notice.window.as_deref(), Some("7d"));
    assert_eq!(notice.until, Some(NOW + 9_000));

    let (answer, notices) = complete(&s.pool, request(Some("chat"))).await;
    assert_eq!(answer.unwrap(), "from b");
    assert!(notices.is_empty(), "the conversation is on b now");
    assert_eq!(
        s.script.calls(),
        ["a", "b", "b"],
        "a is not asked again before it resets"
    );
}

#[tokio::test]
async fn every_account_at_its_limit_fails_with_the_one_back_soonest() {
    let s = setup(
        &["a", "b"],
        &[
            ("a", Answer::Limit("7d", NOW + 9_000)),
            ("b", Answer::Limit("5h", NOW + 600)),
        ],
    );
    let (answer, notices) = complete(&s.pool, request(None)).await;
    let Err(ReasonerError::LimitReached(limit)) = answer else {
        panic!("a limit: {answer:?}");
    };
    assert_eq!(limit.window.as_deref(), Some("5h"));
    assert_eq!(limit.resets_at, Some(NOW + 600));
    assert!(notices.is_empty());
    assert!(s.book.exhausted(&[account("a"), account("b")], NOW));
}

#[tokio::test]
async fn a_limited_account_is_still_tried_when_no_other_takes_the_call() {
    let s = setup(&["a", "b"], &[("b", Answer::Refuse(401))]);
    s.book.limited("a", Some("5h"), NOW + 600, NOW);
    let (answer, _) = complete(&s.pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from a", "its limit ended early");
    assert_eq!(s.script.calls(), ["b", "a"]);
}

#[tokio::test]
async fn a_refused_sign_in_moves_on_and_has_that_token_renewed() {
    let s = setup(&["a", "b"], &[("a", Answer::Refuse(401))]);
    let (answer, notices) = complete(&s.pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from b");
    assert_eq!(
        *s.linked.refused.lock().unwrap(),
        ["a token-a"],
        "the token that was sent is the one refused"
    );
    assert_eq!(notices[0].reason, SwitchReason::SignIn);
    let _ = complete(&s.pool, request(None)).await;
    assert_eq!(s.script.calls(), ["a", "b", "b"], "a cools down");
}

#[tokio::test]
async fn an_account_that_cannot_sign_a_call_is_passed_over() {
    let s = with_linked(
        Linked {
            accounts: vec![account("a"), account("b")],
            signed_out: vec!["a".into()],
            ..Linked::default()
        },
        &[],
    );
    let (answer, notices) = complete(&s.pool, request(None)).await;
    assert_eq!(answer.unwrap(), "from b");
    assert_eq!(s.script.calls(), ["b"]);
    assert_eq!(notices[0].reason, SwitchReason::SignIn);
    assert_eq!(s.book.hold("a", OPUS, NOW), Some(Hold::SignIn));
}

#[tokio::test]
async fn every_sign_in_refused_fails_as_the_first_refusal() {
    let s = setup(
        &["a", "b"],
        &[("a", Answer::Refuse(401)), ("b", Answer::Refuse(403))],
    );
    let (answer, _) = complete(&s.pool, request(None)).await;
    assert!(matches!(
        answer,
        Err(ReasonerError::Api { status: 401, .. })
    ));
    assert_eq!(
        *s.linked.refused.lock().unwrap(),
        ["a token-a"],
        "only a 401 asks for a new token"
    );
}

#[tokio::test]
async fn any_other_error_is_the_calls_own() {
    let s = setup(&["a", "b"], &[("a", Answer::Fail)]);
    let (answer, notices) = complete(&s.pool, request(None)).await;
    assert!(matches!(
        answer,
        Err(ReasonerError::Api { status: 400, .. })
    ));
    assert_eq!(s.script.calls(), ["a"]);
    assert!(notices.is_empty());
}

#[tokio::test]
async fn a_conversation_stays_on_its_account_while_it_has_room() {
    let s = setup(
        &["a", "b"],
        &[("a", Answer::Serve(0.5)), ("b", Answer::Serve(0.1))],
    );
    let (first, _) = complete(&s.pool, request(Some("chat"))).await;
    assert_eq!(first.unwrap(), "from a");
    let (again, _) = complete(&s.pool, request(Some("chat"))).await;
    assert_eq!(again.unwrap(), "from a", "its prompt cache is warm on a");
    let (other, _) = complete(&s.pool, request(Some("other"))).await;
    assert_eq!(other.unwrap(), "from b", "b has the most left");
}

#[tokio::test]
async fn a_conversation_leaves_an_account_near_its_limit_and_says_so() {
    let s = setup(&["a", "b"], &[("a", Answer::Serve(0.97))]);
    let (_, notices) = complete(&s.pool, request(Some("chat"))).await;
    assert!(notices.is_empty());
    let (answer, notices) = complete(&s.pool, request(Some("chat"))).await;
    assert_eq!(answer.unwrap(), "from b");
    let [notice] = notices.as_slice() else {
        panic!("one switch: {notices:?}");
    };
    assert_eq!(notice.reason, SwitchReason::Near);
    assert_eq!(notice.window.as_deref(), Some("5h"));
}

#[tokio::test]
async fn without_accounts_the_resolver_signs_the_call_as_before() {
    let s = with_linked(Linked::default(), &[]);
    let response = s.pool.complete(request(Some("chat"))).await.unwrap();
    assert_eq!(response.message.text_content(), "from legacy");
    assert!(response.trace.plan_usage[0].account.is_none());
    assert!(s.book.status("legacy").is_none());
}

#[tokio::test]
async fn a_refused_sign_in_names_every_account_that_refused_it() {
    let s = setup(
        &["a", "b"],
        &[("a", Answer::Refuse(401)), ("b", Answer::Refuse(401))],
    );
    let (answer, _) = complete(&s.pool, request(None)).await;
    let Err(error) = answer else {
        panic!("a refusal: {answer:?}");
    };
    let (_, named) = aura_core_auth::accounts_named(&error.to_string());
    assert_eq!(named, ["Claude, a@x.com", "Claude, b@x.com"]);
}

#[tokio::test]
async fn a_reached_limit_names_the_accounts_at_it_after_its_reset() {
    let s = setup(&["a"], &[("a", Answer::Limit("5h", NOW + 600))]);
    let (answer, _) = complete(&s.pool, request(None)).await;
    let Err(error) = answer else {
        panic!("a limit: {answer:?}");
    };
    let text = error.to_string();
    assert!(
        text.ends_with("(account: Claude, a@x.com)"),
        "the account follows the summary: {text}"
    );
    assert_eq!(aura_core_auth::accounts_named(&text).1, ["Claude, a@x.com"]);
}

#[tokio::test]
async fn a_resolver_that_tells_no_accounts_apart_names_none() {
    let s = with_linked(Linked::default(), &[("legacy", Answer::Refuse(401))]);
    let (answer, _) = complete(&s.pool, request(None)).await;
    let Err(error) = answer else {
        panic!("a refusal: {answer:?}");
    };
    assert!(aura_core_auth::accounts_named(&error.to_string())
        .1
        .is_empty());
}
