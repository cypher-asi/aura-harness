//! [`Renderer`]: a frame's instances drawn with wgpu in one pass, a
//! scissor rectangle per batch.

mod setup;

use crate::atlas::{Atlas, ATLAS_SIDE};
use crate::fonts::Fonts;
use crate::scene::{self, Instance, Scene};
use zui::{Color, DisplayList};

/// Bytes of one instance: rect and uv (8 × f32), two colours (2 × 4 u8),
/// radius and border (2 × f32), kind (u32).
const INSTANCE: usize = 52;

/// Instances the buffer first has room for.
const FIRST_ROOM: usize = 1024;

/// Draws display lists on one device.
pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    instances: wgpu::Buffer,
    /// Instances `instances` has room for
    room: usize,
    atlas_texture: wgpu::Texture,
    bind: wgpu::BindGroup,
    atlas: Atlas,
    srgb: bool,
    bytes: Vec<u8>,
}

impl Renderer {
    /// A renderer drawing into targets of `format`.
    #[must_use]
    pub fn new(device: wgpu::Device, queue: wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let parts = setup::Parts::new(&device, format);
        let instances = setup::instance_buffer(&device, FIRST_ROOM * INSTANCE);
        Self {
            pipeline: parts.pipeline,
            frame: parts.frame,
            atlas_texture: parts.atlas,
            bind: parts.bind,
            device,
            queue,
            instances,
            room: FIRST_ROOM,
            atlas: Atlas::default(),
            srgb: format.is_srgb(),
            bytes: Vec::new(),
        }
    }

    /// The device it draws with.
    #[must_use]
    pub const fn device(&self) -> &wgpu::Device {
        &self.device
    }

    /// The queue it submits to.
    #[must_use]
    pub const fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Draw `list` (laid out in points) into `target`, `size` pixels, at
    /// `scale` pixels a point, over `clear`.
    pub fn draw(
        &mut self,
        fonts: &Fonts,
        list: &DisplayList,
        target: &wgpu::TextureView,
        size: (u32, u32),
        scale: f32,
        clear: Color,
    ) {
        let size = (size.0.max(1), size.1.max(1));
        let scene = scene::build(list, fonts, &mut self.atlas, size, scale);
        self.upload_atlas();
        self.upload(&scene, size);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("aura-ui-wgpu frame"),
            });
        self.pass(&mut encoder, target, &scene, clear);
        self.queue.submit([encoder.finish()]);
    }

    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        scene: &Scene,
        clear: Color,
    ) {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("aura-ui-wgpu frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(clear_color(clear, self.srgb)),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        for batch in &scene.batches {
            let [x, y, w, h] = batch.scissor;
            if w == 0 || h == 0 {
                continue;
            }
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..4, batch.instances.clone());
        }
    }

    /// Copy the atlas rows changed since the last frame.
    fn upload_atlas(&mut self) {
        let Some(rows) = self.atlas.take_dirty() else {
            return;
        };
        let start = (rows.start * ATLAS_SIDE) as usize;
        let end = (rows.end * ATLAS_SIDE) as usize;
        let Some(texels) = self.atlas.texels.get(start..end) else {
            return;
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: rows.start,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            texels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS_SIDE),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: ATLAS_SIDE,
                height: rows.end - rows.start,
                depth_or_array_layers: 1,
            },
        );
    }

    /// The frame's size and the instances, into their buffers.
    fn upload(&mut self, scene: &Scene, (width, height): (u32, u32)) {
        let mut frame = Vec::with_capacity(16);
        for value in [
            scene::pixels(width),
            scene::pixels(height),
            f32::from(u8::from(self.srgb)),
            0.0,
        ] {
            frame.extend_from_slice(&value.to_le_bytes());
        }
        self.queue.write_buffer(&self.frame, 0, &frame);
        if scene.instances.len() > self.room {
            self.room = scene.instances.len().next_power_of_two();
            self.instances = setup::instance_buffer(&self.device, self.room * INSTANCE);
        }
        self.bytes.clear();
        scene
            .instances
            .iter()
            .for_each(|i| encode(i, &mut self.bytes));
        if !self.bytes.is_empty() {
            self.queue.write_buffer(&self.instances, 0, &self.bytes);
        }
    }
}

/// `instance` as the vertex buffer's bytes, in the order of
/// `setup::ATTRIBUTES`.
pub(crate) fn encode(instance: &Instance, out: &mut Vec<u8>) {
    for value in instance.rect.iter().chain(&instance.uv) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    out.extend_from_slice(&instance.color);
    out.extend_from_slice(&instance.border_color);
    out.extend_from_slice(&instance.radius.to_le_bytes());
    out.extend_from_slice(&instance.border.to_le_bytes());
    out.extend_from_slice(&(instance.kind as u32).to_le_bytes());
}

/// `color` as the clear colour of a target that is sRGB or not.
fn clear_color(color: Color, srgb: bool) -> wgpu::Color {
    let channel = |byte: u8| {
        let value = f64::from(byte) / 255.0;
        if srgb && value > 0.04045 {
            ((value + 0.055) / 1.055).powf(2.4)
        } else if srgb {
            value / 12.92
        } else {
            value
        }
    };
    wgpu::Color {
        r: channel(color.r),
        g: channel(color.g),
        b: channel(color.b),
        a: f64::from(color.a) / 255.0,
    }
}
