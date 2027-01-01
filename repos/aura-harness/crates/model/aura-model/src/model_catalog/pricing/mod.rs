//! List prices, how a call's tokens are billed, and which model
//! supersedes which. The prices themselves are in [`table`]; how a
//! model id finds its row is in [`matching`].

mod matching;
mod table;

use super::{backend_for, live_model_info, model_key, ModelBackend};
use crate::Usage;
use matching::{closest_price, exact_price, family_version, price_key};

pub use matching::note_unpriced_model;

/// API list price of a model, in USD per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Price {
    input: f64,
    output: f64,
    cache_write: f64,
    cache_read: f64,
}

/// List price of `model` as listed for it: the table's row for it or a
/// dated snapshot of it, else the price its provider listed (see [the
/// module docs](super#live-model-info)). `None` for local models.
fn list_price(model: &str) -> Option<Price> {
    if backend_for(model) == ModelBackend::Local {
        return None;
    }
    let key = model_key(model);
    exact_price(&price_key(&key)).or_else(|| {
        live_model_info(model)
            .and_then(|info| info.price)
            .map(|live| Price {
                input: live.input,
                output: live.output,
                cache_write: live.cache_write,
                cache_read: live.cache_read,
            })
    })
}

/// The price `model`'s calls are billed at: its [`list_price`], else
/// its closest relative's in the table (see [`matching`]).
fn billed_price(model: &str) -> Option<Price> {
    list_price(model).or_else(|| {
        if backend_for(model) == ModelBackend::Local {
            return None;
        }
        closest_price(&price_key(&model_key(model)))
    })
}

/// Whether `newer` leaves no reason to send work to `older`: it is a
/// later version of the same model family, and no kind of token costs
/// more on it. A model whose name has no version or whose own price is
/// not listed supersedes nothing, and nothing supersedes it.
#[must_use]
pub fn supersedes(newer: &str, older: &str) -> bool {
    let (Some(new), Some(old)) = (list_price(newer), list_price(older)) else {
        return false;
    };
    let (Some((new_family, new_version)), Some((old_family, old_version))) = (
        family_version(&model_key(newer)),
        family_version(&model_key(older)),
    ) else {
        return false;
    };
    new_family == old_family
        && new_version > old_version
        && new.input <= old.input
        && new.output <= old.output
        && new.cache_write <= old.cache_write
        && new.cache_read <= old.cache_read
}

/// A call's prompt and output tokens, split the way they are billed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BilledTokens {
    /// Prompt tokens neither read from nor written to the cache
    pub uncached_input: u64,
    /// Prompt tokens written to the cache
    pub cache_write: u64,
    /// Prompt tokens read from the cache
    pub cache_read: u64,
    /// Output tokens
    pub output: u64,
}

/// Split `usage` of a call to `model` the way it is billed.
#[must_use]
pub fn billed_tokens(model: &str, usage: &Usage) -> BilledTokens {
    let cache_read = usage.cache_read_input_tokens.unwrap_or(0);
    let cache_write = usage.cache_creation_input_tokens.unwrap_or(0);
    // OpenAI counts cached tokens inside `input_tokens`; Anthropic-format
    // responses report them on top of it. Only the ChatGPT route and
    // aura-gateway's GPT aliases answer in OpenAI shape: OpenRouter's
    // `/v1/messages` (and the local server's) reports Anthropic-format
    // usage whatever model is upstream. Pass the id the call asked for:
    // the name an answer comes back with does not say which endpoint
    // reported it.
    let openai = match backend_for(model) {
        ModelBackend::Chatgpt | ModelBackend::Grok => true,
        ModelBackend::Router => model_key(model).starts_with("gpt-"),
        ModelBackend::Local | ModelBackend::Claude | ModelBackend::OpenRouter => false,
    };
    let uncached_input = if openai {
        usage.input_tokens.saturating_sub(cache_read)
    } else {
        usage.input_tokens
    };
    BilledTokens {
        uncached_input,
        cache_write,
        cache_read,
        output: usage.output_tokens,
    }
}

/// Tokens a model call used: its whole prompt (cached or not) plus output.
#[must_use]
pub fn call_tokens(model: &str, usage: &Usage) -> u64 {
    let tokens = billed_tokens(model, usage);
    tokens.uncached_input + tokens.cache_write + tokens.cache_read + tokens.output
}

/// What a model call costs at API list prices, in USD: at its own price,
/// or its closest relative's when the table does not list it. `None`
/// for local models and models with no reasonable match.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn estimate_cost_usd(model: &str, usage: &Usage) -> Option<f64> {
    let price = billed_price(model)?;
    let tokens = billed_tokens(model, usage);
    let micro_usd = tokens.uncached_input as f64 * price.input
        + tokens.cache_write as f64 * price.cache_write
        + tokens.cache_read as f64 * price.cache_read
        + tokens.output as f64 * price.output;
    Some(micro_usd / 1_000_000.0)
}

#[cfg(test)]
mod tests;
