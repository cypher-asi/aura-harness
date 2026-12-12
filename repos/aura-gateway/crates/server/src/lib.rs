//! aura-gateway's HTTP service: the LLM proxy and billing router for
//! Aura. [`app::router_from_env`] builds it; the `aura-gateway` binary
//! serves it on a port of its own, and `aura-gateway-vercel` serves it as
//! a Vercel Function.

pub mod app;
pub mod background;
mod handlers;
mod router;
mod state;
#[cfg(test)]
mod test_zauth;
