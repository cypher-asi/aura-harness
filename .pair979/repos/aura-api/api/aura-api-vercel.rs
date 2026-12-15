//! aura-api as a Vercel Function (Vercel's Rust runtime, on Fluid
//! compute). `vercel.json` rewrites every path here; the router serves
//! them all. The code is in `crates/aura-api-vercel`; this file is only
//! where Vercel looks for the function.

use aura_api_vercel::{handle, init_logging, router_from_env};
use vercel_runtime::{run, service_fn, Error, Request};

#[tokio::main]
async fn main() -> Result<(), Error> {
    init_logging();
    let router = match router_from_env().await {
        Ok(router) => router,
        Err(error) => {
            // The setting at fault is named, never its value.
            tracing::error!(%error, "aura-api could not start");
            return Err(error);
        }
    };
    run(service_fn(move |request: Request| {
        let router = router.clone();
        async move { handle(router, request).await }
    }))
    .await
}
