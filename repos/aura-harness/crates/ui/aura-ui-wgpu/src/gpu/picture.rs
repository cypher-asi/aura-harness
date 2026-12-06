//! The scene's picture as a texture of its own: the image viewer's image
//! at the screen's pixels, which the atlas (1024 pixels wide, shared with
//! every glyph) can't hold.
//!
//! The pixels go up once, when the picture's id changes; a frame without
//! one keeps a blank pixel bound, so the bind group is always whole and a
//! large picture's memory goes once the viewer closes.

use super::{Renderer, Texture};
use crate::scene::Picture;

/// The picture's texture and which picture it holds, `None` for the
/// blank pixel.
pub(super) struct PictureTexture {
    texture: Texture,
    key: Option<(u64, u32, u32)>,
}

impl PictureTexture {
    /// One blank, transparent pixel.
    pub(super) fn blank(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self {
            texture: texture_of(device, queue, (1, 1), &[0; 4]),
            key: None,
        }
    }

    /// What the shader reads.
    pub(super) const fn view(&self) -> &wgpu::TextureView {
        &self.texture.view
    }
}

impl Renderer {
    /// Hold `picture` in the picture texture, sending its pixels only when
    /// it is another than the one held; the blank pixel when there is
    /// none.
    pub(super) fn sync_picture(&mut self, picture: Option<&Picture>) {
        let key = picture.map(|p| (p.id, p.width, p.height));
        if key == self.picture.key {
            return;
        }
        let limit = self.atlas_limit();
        self.picture = match picture {
            Some(p) if fits(p, limit) => PictureTexture {
                texture: texture_of(&self.device, &self.queue, (p.width, p.height), &p.rgba),
                key,
            },
            Some(p) => {
                tracing::warn!(
                    width = p.width,
                    height = p.height,
                    limit,
                    "the picture is too large"
                );
                PictureTexture::blank(&self.device, &self.queue)
            }
            None => PictureTexture::blank(&self.device, &self.queue),
        };
        self.rebind();
    }

    /// The size of the picture the texture holds, if it holds one.
    #[cfg(any(test, feature = "offscreen"))]
    pub(super) const fn picture_size(&self) -> Option<(u32, u32)> {
        match self.picture.key {
            Some(_) => Some(self.picture.texture.size),
            None => None,
        }
    }
}

/// Whether `picture` is whole and a texture can be that large.
fn fits(picture: &Picture, limit: u32) -> bool {
    let (w, h) = (picture.width, picture.height);
    w > 0 && h > 0 && w <= limit && h <= limit && picture.rgba.len() == w as usize * h as usize * 4
}

/// A texture of `size` holding `rgba`, as the shader reads the atlas:
/// texel for pixel, never filtered.
fn texture_of(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    (width, height): (u32, u32),
    rgba: &[u8],
) -> Texture {
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("aura picture"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: None,
        },
        size,
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    Texture {
        texture,
        size: (width, height),
        view,
    }
}
