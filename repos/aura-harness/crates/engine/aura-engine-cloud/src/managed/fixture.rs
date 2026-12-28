//! Socket-free tests of the real HTTP routes. Each mock origin exists for
//! one Tokio runtime. Other origins still use the regular client.
use std::collections::HashMap;
use std::sync::LazyLock;

use axum::{body::Body, http::Request, Router};
use parking_lot::Mutex;
use tonic::codegen::Service;

static ROUTES: LazyLock<Mutex<HashMap<String, Router>>> = LazyLock::new(Mutex::default);

struct Origin(String);
impl Drop for Origin {
    fn drop(&mut self) {
        ROUTES.lock().remove(&self.0);
    }
}

pub(crate) fn serve(router: Router) -> String {
    let url = format!("http://{}.invalid", uuid::Uuid::new_v4());
    ROUTES.lock().insert(url.clone(), router);
    let guard = Origin(url.clone());
    tokio::spawn(async move {
        let _origin = guard;
        std::future::pending::<()>().await;
    });
    url
}

/// A provider signed in to the in-process launch API.
pub(crate) fn launch_provider(dir: &tempfile::TempDir, app: Router) -> super::ManagedProvider {
    let origin = serve(app);
    let mut fleet = super::tests::provider(dir);
    super::tests::sign_in(&fleet, aura_launch::fake::TOKEN);
    fleet.endpoint = format!("{origin}/v1/cloud/fleet");
    fleet
}

pub(crate) async fn send(builder: reqwest::RequestBuilder) -> reqwest::Result<reqwest::Response> {
    let (client, request) = builder.build_split();
    let request = request?;
    let origin = request.url().origin().ascii_serialization();
    let route = ROUTES.lock().get(&origin).cloned();
    let Some(mut route) = route else {
        return client.execute(request).await;
    };
    let bytes = request
        .body()
        .map(|b| b.as_bytes().unwrap().to_vec())
        .unwrap_or_default();
    let mut http = Request::builder()
        .method(request.method())
        .uri(request.url().as_str())
        .body(Body::from(bytes))
        .unwrap();
    *http.headers_mut() = request.headers().clone();
    let response = route.call(http).await.unwrap();
    let (parts, body) = response.into_parts();
    let bytes = axum::body::to_bytes(body, 2 * 1024 * 1024).await.unwrap();
    Ok(axum::http::Response::from_parts(parts, bytes).into())
}
