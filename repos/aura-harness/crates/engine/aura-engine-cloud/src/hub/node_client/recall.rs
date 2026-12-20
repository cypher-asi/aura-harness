//! A scoped seal is never interchangeable with a permanent fork seal.
use super::*;

impl NodeClient {
    pub(in crate::hub) async fn recall_branches(&self) -> CloudResult<Vec<(String, String)>> {
        self.read(
            "recall branches",
            self.http
                .get(format!("{}/v1/workspace/recall-branches", self.base)),
        )
        .await
    }

    pub(in crate::hub) async fn seal(
        &self,
        agent: AgentId,
        transfer: uuid::Uuid,
    ) -> CloudResult<SealResponse> {
        self.read(
            "seal",
            self.http.post(format!(
                "{}/v1/sync/seal/{}/{transfer}",
                self.base,
                agent.to_hex()
            )),
        )
        .await
    }

    pub(in crate::hub) async fn release_recall(
        &self,
        agent: AgentId,
        transfer: uuid::Uuid,
    ) -> CloudResult<()> {
        self.read(
            "release",
            self.http.post(format!(
                "{}/v1/sync/release/{}/{transfer}",
                self.base,
                agent.to_hex()
            )),
        )
        .await
    }
}
