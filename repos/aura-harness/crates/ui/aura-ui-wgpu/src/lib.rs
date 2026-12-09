//! `aura-ui-wgpu`: draws a zui display list with wgpu, for the phone app
//! (Metal on iOS; Vulkan, GL, Metal or DX12 for its preview window and
//! tests).
//!
//! Layer: ui
//!
//! A frame is one render pass: every box and glyph is an instance of one
//! pipeline, batched by clip ([`Renderer::draw`]). Boxes are rounded
//! rectangles with a border, shaped in the fragment shader; text is
//! shaped with cosmic-text in the bundled faces ([`Fonts`], which also
//! measures it for zui's layout) and drawn from a glyph atlas. Layers'
//! opacity, offset and scale are applied on the CPU.
//!
//! It is not the desktop's renderer, which is built around a terminal
//! cell grid; it depends on no aura crate.
//!
//! What it leaves out: images (`Item::Image` draws nothing), and real
//! blur (a shadow is the box offset and grown, at half its alpha).

mod atlas;
mod display;
mod fonts;
mod gpu;
mod icons;
mod offscreen;
mod png;
mod scene;

pub use display::Display;
pub use fonts::Fonts;
pub use gpu::Renderer;
pub use icons::glyph as icon_glyph;
pub use offscreen::{device, Offscreen, RenderError};
pub use png::png;

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it.
use workspace_hack as _;
