//! The HTTP calls of a launch: one place that builds each request and
//! reads each answer, a [`LaunchView`] or the server's [`ErrorBody`].

use aura_core_auth::Owner;
use aura_launch::wire::{Capabilities, ErrorBody, LaunchView};
use reqwest::{Method, StatusCode};
use serde::Serialize;
use uuid::Uuid;

use super::super::{invalid, send, CloudResult, ManagedProvider};
use crate::CloudError;

/// The longest answer read.
const MAX_ANSWER: usize = 256 * 1024;

/// One launch request.
#[derive(Debug, Clone, Copy)]
pub(super) enum Call {
    Start,
    Advance(Uuid),
    Ready(Uuid),
    View(Uuid),
    Sleep(Uuid),
    Wake(Uuid),
    Claim,
    Cancel(Uuid),
}

impl Call {
    pub(super) const fn id(self) -> Option<Uuid> {
        match self {
            Self::Start | Self::Claim => None,
            Self::Advance(id)
            | Self::Ready(id)
            | Self::View(id)
            | Self::Sleep(id)
            | Self::Wake(id)
            | Self::Cancel(id) => Some(id),
        }
    }

    pub(super) const fn op(self) -> &'static str {
        match self {
            Self::Start => "launch start",
            Self::Advance(_) => "launch advance",
            Self::Ready(_) => "launch ready",
            Self::View(_) => "launch status",
            Self::Sleep(_) => "launch sleep",
            Self::Wake(_) => "launch wake",
            Self::Claim => "launch claim",
            Self::Cancel(_) => "launch cancel",
        }
    }
}

impl ManagedProvider {
    /// The API's `/v1/cloud/launches` origin.
    fn launches(&self) -> String {
        self.endpoint
            .replace("/v1/cloud/fleet", "/v1/cloud/launches")
    }

    pub(super) async fn capabilities(&self) -> CloudResult<Option<Capabilities>> {
        let url = format!("{}/capabilities", self.launches());
        let response = send(self.client.get(url))
            .await
            .map_err(|err| self.request_error("launch capabilities", &err))?;
        if response.status() == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        if !response.status().is_success() {
            return Err(self.refusal("launch capabilities", response, None).await);
        }
        self.read_json("launch capabilities", response, 4096)
            .await
            .map(Some)
    }

    pub(super) async fn launch_call(
        &self,
        call: Call,
        body: &(impl Serialize + Sync),
    ) -> CloudResult<LaunchView> {
        self.launch_call_as(&self.owner(), call, body).await
    }

    pub(super) async fn launch_call_as(
        &self,
        owner: &Owner,
        call: Call,
        body: &(impl Serialize + Sync),
    ) -> CloudResult<LaunchView> {
        let base = self.launches();
        let (method, url) = match call {
            Call::Start => (Method::POST, base),
            Call::Advance(id) => (Method::POST, format!("{base}/{id}/advance")),
            Call::Ready(id) => (Method::POST, format!("{base}/{id}/ready")),
            Call::Sleep(id) => (Method::POST, format!("{base}/{id}/sleep")),
            Call::Wake(id) => (Method::POST, format!("{base}/{id}/wake")),
            Call::View(id) => (Method::GET, format!("{base}/{id}")),
            Call::Claim => (Method::POST, format!("{base}/claim")),
            Call::Cancel(id) => (Method::DELETE, format!("{base}/{id}")),
        };
        // Refresh the authorization on each request, but never carry a
        // node token or plan across a sign-out or switch of accounts.
        let check_owner = || {
            if &self.owner() == owner {
                Ok(())
            } else {
                Err(CloudError::Auth(
                    "Cloud account changed during launch.".into(),
                ))
            }
        };
        check_owner()?;
        let mut request = self.agent_request(method.clone(), url).await?;
        check_owner()?;
        if method == Method::POST {
            request = request.json(body);
        }
        let response = send(request)
            .await
            .map_err(|err| self.request_error(call.op(), &err))?;
        let view = self.launch_answer(call.op(), response).await?;
        check_owner()?;
        if call.id().is_some_and(|expected| view.id != expected) {
            return Err(invalid(call.op()));
        }
        Ok(view)
    }

    /// A view, or the server's failure. A 5xx without a failure body (a
    /// proxy, a killed function) is unanswered and may be retried.
    async fn launch_answer(
        &self,
        op: &'static str,
        response: reqwest::Response,
    ) -> CloudResult<LaunchView> {
        let status = response.status();
        if status == StatusCode::OK {
            return self.read_json(op, response, MAX_ANSWER).await;
        }
        match self.read_json::<ErrorBody>(op, response, MAX_ANSWER).await {
            Ok(body) => Err(CloudError::Launch(Box::new(body.error))),
            Err(_) if status.is_server_error() || status == StatusCode::REQUEST_TIMEOUT => {
                Err(CloudError::Transport {
                    endpoint: "cloud launches".into(),
                    message: format!("{op} answered HTTP {status}"),
                })
            }
            Err(error) => Err(error),
        }
    }
}
