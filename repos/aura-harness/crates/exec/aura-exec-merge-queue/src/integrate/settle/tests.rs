use super::*;
use crate::forge::{CheckState, MergeOutcome, PrRequest};
use crate::report::PrRef;
use async_trait::async_trait;
use std::sync::Mutex;

/// A forge whose `pr` reads give `views` in turn, the last one forever.
struct Views {
    views: Vec<(PrState, &'static str)>,
    reads: Mutex<usize>,
}

impl Views {
    fn new(views: &[(PrState, &'static str)]) -> Self {
        Self {
            views: views.to_vec(),
            reads: Mutex::new(0),
        }
    }

    fn reads(&self) -> usize {
        *self.reads.lock().unwrap()
    }
}

#[async_trait]
impl Forge for Views {
    async fn open_or_find(&self, _request: &PrRequest<'_>) -> Result<PullRequest, ForgeError> {
        Err(ForgeError::Failed("not used".to_string()))
    }

    async fn pr(&self, number: u64) -> Result<PullRequest, ForgeError> {
        let mut reads = self.reads.lock().unwrap();
        let at = (*reads).min(self.views.len() - 1);
        *reads += 1;
        let (state, head) = self.views[at];
        Ok(PullRequest {
            pr: PrRef {
                number,
                url: String::new(),
            },
            state,
            head: head.to_string(),
            merge_commit: None,
        })
    }

    async fn comment(&self, _number: u64, _body: &str) -> Result<(), ForgeError> {
        Ok(())
    }

    async fn close(&self, _number: u64, _body: &str) -> Result<(), ForgeError> {
        Ok(())
    }

    async fn set_status(
        &self,
        _sha: &str,
        _state: CheckState,
        _text: &str,
    ) -> Result<(), ForgeError> {
        Ok(())
    }

    async fn merge(&self, _number: u64, _head: &str) -> Result<MergeOutcome, ForgeError> {
        Ok(MergeOutcome::Refused("not used".to_string()))
    }
}

const NO_WAITS: [Duration; 7] = [Duration::ZERO; 7];

#[tokio::test]
async fn a_stale_view_is_read_again_until_it_shows_the_push() {
    let forge = Views::new(&[
        (PrState::Open, "before"),
        (PrState::Open, "before"),
        (PrState::Open, "pushed"),
    ]);
    let now = read_after_push(&forge, 7, "pushed", "before", &NO_WAITS)
        .await
        .unwrap();
    assert_eq!(now.head, "pushed");
    assert_eq!(forge.reads(), 3);
}

#[tokio::test]
async fn another_head_or_a_closed_pr_is_returned_at_once() {
    for (state, head) in [
        (PrState::Open, "someone-else"),
        (PrState::Open, "pushed"),
        (PrState::Closed, "before"),
        (PrState::Merged, "before"),
    ] {
        let forge = Views::new(&[(state, head), (PrState::Open, "pushed")]);
        let now = read_after_push(&forge, 7, "pushed", "before", &NO_WAITS)
            .await
            .unwrap();
        assert_eq!((now.state, now.head.as_str()), (state, head));
        assert_eq!(forge.reads(), 1, "{state:?} {head}");
    }
}

#[tokio::test]
async fn a_view_that_stays_stale_is_read_once_per_wait_then_returned() {
    let forge = Views::new(&[(PrState::Open, "before")]);
    let now = read_after_push(&forge, 7, "pushed", "before", &NO_WAITS)
        .await
        .unwrap();
    assert_eq!(now.head, "before");
    assert_eq!(forge.reads(), NO_WAITS.len() + 1);
}

#[test]
fn the_waits_add_up_to_about_thirty_seconds() {
    let total: Duration = SETTLE_WAITS.iter().sum();
    assert!(
        (Duration::from_secs(25)..=Duration::from_secs(35)).contains(&total),
        "{total:?}"
    );
}
