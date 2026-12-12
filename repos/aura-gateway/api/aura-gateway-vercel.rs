//! aura-gateway as a Vercel Function (Vercel's Rust runtime, on Fluid
//! compute). `vercel.json` rewrites every path here; the gateway's router
//! serves them all. The code is in `crates/vercel`; this file is only
//! where Vercel looks for the function.

use aura_gateway_vercel::{handle, init_logging, router_from_env};
use vercel_runtime::{run, service_fn, AppState, Error, Request};

#[tokio::main]
async fn main() -> Result<(), Error> {
    init_logging();
    let router = match router_from_env().await {
        Ok(router) => router,
        Err(error) => {
            // The setting at fault is named, never its value.
            tracing::error!(%error, "aura-gateway could not start");
            return Err(error);
        }
    };
    run(service_fn(move |request: Request, runtime: AppState| {
        let router = router.clone();
        async move { handle(router, runtime, request).await }
    }))
    .await
}
