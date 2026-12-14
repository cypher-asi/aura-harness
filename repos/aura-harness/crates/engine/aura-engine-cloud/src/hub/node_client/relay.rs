use super::NodeClient;
use aura_config::BoxdToken;

impl NodeClient {
    /// Keep the fleet client's no-redirect policy for the scoped API grant.
    pub(crate) fn relay(
        name: String,
        base: String,
        grant: BoxdToken,
        http: reqwest::Client,
    ) -> Self {
        Self {
            node: name,
            base,
            token: super::NodeToken::new(grant),
            http,
            incumbent_only: true,
            exec: None,
        }
    }

    pub(super) fn require_unrestricted(
        &self,
    ) -> Result<(), aura_exec_merge_queue::runner::RunnerError> {
        if self.incumbent_only {
            return Err(aura_exec_merge_queue::runner::RunnerError(
                "not available on an incumbent-only session".into(),
            ));
        }
        Ok(())
    }
}
