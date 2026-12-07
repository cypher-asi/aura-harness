//! The session's side of changing the subscription
//! (`BillingRequest::Act`): open a Stripe page or cancel, then watch the
//! subscription until z-billing shows the change, answering with
//! `BillingUpdate::Action` (`docs/billing.md`, Subscribing and
//! cancelling).
//!
//! # Invariants
//!
//! * Nothing here charges money. Subscribing and managing only open a
//!   Stripe page, where the user confirms; cancelling ends the plan with
//!   its period, and the page asked the user to confirm it first.
//! * Only an `https` link with no blanks, quotes or control characters is
//!   handed to the browser opener.
//! * A watch ends: when z-billing shows the change (`Done`), when its time
//!   is up (`NotYet`), when the token is refused or the gateway lacks the
//!   route (`Failed`), or when a newer action aborts it (`super::handle`).
//!   Other read failures are taken as passing and the watch goes on.

use std::sync::Arc;
use std::time::Duration;

use super::client::{Gateway, ReadError};
use super::map::subscription_state;
use aura_ui::events::{ActionOutcome, BillingAction, BillingUpdate, SubscriptionState};
use aura_ui::UiCommand;
use tokio::sync::mpsc;

/// Opens a link in the user's browser; whether a browser was started.
pub(crate) type Opener = Arc<dyn Fn(&str) -> bool + Send + Sync>;

/// How often, and for how long, the subscription is read after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Watch {
    pub(crate) every: Duration,
    pub(crate) for_at_most: Duration,
}

/// After Stripe Checkout opened: the user may take a while to pay.
pub(crate) const SUBSCRIBE_WATCH: Watch = Watch {
    every: Duration::from_secs(5),
    for_at_most: Duration::from_secs(30 * 60),
};

/// After a cancel: Stripe's webhook usually reaches z-billing in seconds.
pub(crate) const CANCEL_WATCH: Watch = Watch {
    every: Duration::from_secs(2),
    for_at_most: Duration::from_secs(2 * 60),
};

/// The longest link handed to the browser.
const MAX_LINK: usize = 4096;

/// How an action is carried out: the browser opener and the watches.
#[derive(Clone)]
pub(crate) struct Acting {
    pub(crate) open: Opener,
    pub(crate) subscribe: Watch,
    pub(crate) cancel: Watch,
}

impl Acting {
    /// The real browser and watches.
    pub(crate) fn live() -> Self {
        Self {
            open: Arc::new(aura_auth::open_browser),
            subscribe: SUBSCRIBE_WATCH,
            cancel: CANCEL_WATCH,
        }
    }
}

/// What the subscription must show for a watch to end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    /// A subscription, in any state
    Subscribed,
    /// No subscription, or one that ends with its period
    Cancelled,
}

impl Wanted {
    fn met(self, state: Option<&SubscriptionState>) -> bool {
        match self {
            Self::Subscribed => state.is_some(),
            Self::Cancelled => matches!(state, None | Some(SubscriptionState::Cancelled)),
        }
    }
}

/// Carry out `action` against the gateway at `base` with `token`, telling
/// the UI over `commands` what came of it.
pub(crate) async fn act(
    commands: mpsc::Sender<UiCommand>,
    generation: u64,
    base: String,
    token: Option<String>,
    action: BillingAction,
    acting: Acting,
) {
    let say = |outcome: ActionOutcome| {
        let commands = commands.clone();
        async move {
            let update = BillingUpdate::Action { action, outcome };
            // A closed channel means the UI is gone; nobody is left to tell.
            let _ = commands.send(UiCommand::Billing(generation, update)).await;
        }
    };
    let Some(token) = token else {
        say(ActionOutcome::Failed(SIGNED_OUT.to_string())).await;
        return;
    };
    let gateway = match Gateway::new(&base, token) {
        Ok(gateway) => gateway,
        Err(message) => return say(ActionOutcome::Failed(message)).await,
    };
    match action {
        BillingAction::Subscribe(plan) => {
            let link = gateway.checkout(plan).await;
            let opened = open(
                &gateway,
                link,
                &acting,
                "Stripe Checkout",
                "checkout.stripe.com",
            );
            let watching = matches!(opened, ActionOutcome::Opened);
            say(opened).await;
            if watching {
                say(watch(&gateway, acting.subscribe, Wanted::Subscribed).await).await;
            }
        }
        BillingAction::Manage => {
            let link = gateway.portal().await;
            say(open(
                &gateway,
                link,
                &acting,
                "The Stripe billing portal",
                "billing.stripe.com",
            ))
            .await;
        }
        BillingAction::Cancel => say(cancel(&gateway, acting.cancel).await).await,
    }
}

async fn cancel(gateway: &Gateway, polling: Watch) -> ActionOutcome {
    match gateway.cancel().await {
        Ok(()) => watch(gateway, polling, Wanted::Cancelled).await,
        Err(error) => ActionOutcome::Failed(
            error.action_message(gateway.base(), "Your plan could not be cancelled"),
        ),
    }
}

/// What a page is told when nobody is signed in.
const SIGNED_OUT: &str = "Sign in to zOS first (Profile › Overview › Sign in).";

/// Open `link`, the answer for `page`, in the browser: `Opened`, or
/// `Failed` with why.
fn open(
    gateway: &Gateway,
    link: Result<String, ReadError>,
    acting: &Acting,
    page: &str,
    host: &str,
) -> ActionOutcome {
    let what = format!("{page} could not be opened");
    let url = match link {
        Ok(url) => url,
        Err(error) => {
            tracing::warn!(page, "Billing link failed");
            return ActionOutcome::Failed(error.action_message(gateway.base(), &what));
        }
    };
    if !is_safe_link(&url, host) {
        tracing::warn!(page, "Billing link refused");
        return ActionOutcome::Failed(format!("{what}: unexpected Stripe link."));
    }
    if !(acting.open)(&url) {
        return ActionOutcome::Failed(format!("{what}: start a browser and try again."));
    }
    ActionOutcome::Opened
}

/// Whether `url` may be handed to the browser: `https`, not too long,
/// and with no blank, quote, angle bracket or control character that a
/// shell or a terminal could take as more than a link.
pub(crate) fn is_safe_link(url: &str, host: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    // Compare the entire literal authority; reject userinfo, explicit ports and
    // encoded delimiters rather than depending on browser normalization.
    rest.split(['/', '?', '#'])
        .next()
        .is_some_and(|authority| authority.eq_ignore_ascii_case(host))
        && url.len() <= MAX_LINK
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || "\"'`<>\\^{}|".contains(c))
}

/// Read the subscription every `watch.every` until it shows `wanted`.
async fn watch(gateway: &Gateway, watch: Watch, wanted: Wanted) -> ActionOutcome {
    let deadline = tokio::time::Instant::now() + watch.for_at_most;
    loop {
        match gateway.subscription().await {
            Ok(wire) => {
                let state = subscription_state(wire.status.as_deref(), wire.is_subscribed);
                if wanted.met(state.as_ref()) {
                    return ActionOutcome::Done;
                }
            }
            Err(
                error @ (ReadError::Unauthorized | ReadError::NotServed | ReadError::Capability(_)),
            ) => {
                return ActionOutcome::Failed(error.message(gateway.base()));
            }
            // Passing: the next read may work.
            Err(_) => tracing::debug!("Billing watch read failed"),
        }
        if tokio::time::Instant::now() + watch.every > deadline {
            return ActionOutcome::NotYet;
        }
        tokio::time::sleep(watch.every).await;
    }
}
