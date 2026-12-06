//! A frame's quads drawn by the GPU: the whole display list is one
//! buffer of instances and one draw call, over the atlas as one texture.
//!
//! The picture is the one [`crate::raster`] paints. Quads are whole
//! pixels and the atlas is read texel for pixel, so nothing is filtered,
//! and the target is not an sRGB one: colors are blended as the bytes
//! they are, as the CPU rasterizer blends them.

#[cfg(test)]
mod encoding_tests;
mod frame;
#[cfg(any(test, feature = "offscreen"))]
mod offscreen;
mod picture;
mod setup;
mod window;

#[cfg(any(test, feature = "offscreen"))]
pub use offscreen::Offscreen;
pub use window::Gpu;

/// Bytes of one quad in the instance buffer.
const INSTANCE: usize = 32;

/// Bytes of the shader's `Frame` before its zooms: the target's size.
const FRAME_HEAD: usize = 16;
/// Bytes of one `Zoom` of the shader's `Frame`.
const ZOOM_BYTES: usize = 48;
/// Bytes of the shader's `Frame` uniform.
const FRAME_BYTES: usize = FRAME_HEAD + crate::scene::MOST_ZOOMS * ZOOM_BYTES;

/// Quads the instance buffer starts with room for.
const ROOM: u64 = 4096;

/// The atlas or the picture as a texture, and the view the shader reads.
struct Texture {
    texture: wgpu::Texture,
    size: (u32, u32),
    view: wgpu::TextureView,
}

/// Draws [`crate::scene::Scene`]s into textures of one format.
struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    /// The target's size, for the shader
    frame: wgpu::Buffer,
    instances: wgpu::Buffer,
    /// Bytes `instances` holds
    room: u64,
    /// The frame's instances, before they are uploaded
    bytes: Vec<u8>,
    /// The instances last uploaded, as `instances` holds them
    uploaded: Vec<u8>,
    /// The byte ranges of `bytes` that differ from `uploaded`
    runs: Vec<std::ops::Range<usize>>,
    atlas: Option<Texture>,
    /// The scene's picture as a texture, or a blank pixel when it has
    /// none, so the shader always has one bound
    picture: picture::PictureTexture,
    /// The frame's size, the atlas and the picture as the shader is
    /// bound to them; made again when either texture is
    bind: Option<wgpu::BindGroup>,
}

impl Renderer {
    /// The tallest atlas this device takes as a texture.
    fn atlas_limit(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// The size of the atlas the texture holds, if there is one.
    #[cfg(any(test, feature = "offscreen"))]
    fn atlas_size(&self) -> Option<(u32, u32)> {
        self.atlas.as_ref().map(|kept| kept.size)
    }
}
