//! What happens every frame: the atlas's new rows and the quads go up,
//! and one pass draws them.

use super::setup::instance_buffer;
use super::{Renderer, Texture, FRAME_BYTES, FRAME_HEAD, INSTANCE, ZOOM_BYTES};
use crate::scene::{Fill, Quad, Scene, Zoom, MOST_ZOOMS};
use crate::text::AtlasRows;
use std::ops::Range;

/// Changes this few bytes apart go up as one run, with what is between.
const GAP: usize = 16 * INSTANCE;
/// Most runs written apart. A frame that changes in more places goes up
/// as one run from its first change to its last.
const MOST_RUNS: usize = 32;

impl Renderer {
    /// Draw `scene` over all of `target`, which is `size` pixels, from
    /// the atlas as uploaded.
    pub(super) fn draw(&mut self, scene: &Scene, target: &wgpu::TextureView, size: (u32, u32)) {
        // As many quads as an instance count can say; a frame has
        // thousands.
        let count = u32::try_from(scene.quads.len()).unwrap_or(u32::MAX);
        self.sync_picture(scene.picture.as_deref());
        let used = self.upload_instances(scene, count);
        self.upload_frame(size, &scene.zooms);
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        self.pass(&mut encoder, scene, target, count, used);
        self.queue.submit([encoder.finish()]);
    }

    /// Encode the first `count` quads of `scene` and write those that
    /// changed since the last frame to the instance buffer, all of them
    /// when it grows to fit; the bytes they take.
    fn upload_instances(&mut self, scene: &Scene, count: u32) -> u64 {
        self.bytes.clear();
        self.bytes.reserve(scene.quads.len() * INSTANCE);
        for quad in scene.quads.iter().take(count as usize) {
            encode(&mut self.bytes, quad);
        }
        let used = self.bytes.len() as u64;
        if used > self.room {
            self.room = used.next_power_of_two();
            self.instances = instance_buffer(&self.device, self.room);
            self.uploaded.clear();
        }
        changed_runs(&self.uploaded, &self.bytes, &mut self.runs);
        for run in &self.runs {
            let at = run.start as u64;
            self.queue
                .write_buffer(&self.instances, at, &self.bytes[run.clone()]);
        }
        std::mem::swap(&mut self.bytes, &mut self.uploaded);
        used
    }

    /// The target's size and the scene's zooms, for the vertex shader.
    fn upload_frame(&self, size: (u32, u32), zooms: &[Option<Zoom>; MOST_ZOOMS]) {
        self.queue
            .write_buffer(&self.frame, 0, &frame_uniform(size, zooms));
    }

    /// Clear `target` to the background and draw the `count` instances.
    fn pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        scene: &Scene,
        target: &wgpu::TextureView,
        count: u32,
        used: u64,
    ) {
        let [red, green, blue, _] = scene.background.map(|level| f64::from(level) / 255.0);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("aura frame"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color {
                        r: red,
                        g: green,
                        b: blue,
                        a: 1.0,
                    }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        if let Some(bind) = self.bind.as_ref().filter(|_| count > 0) {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..used));
            pass.draw(0..4, 0..count);
        }
    }

    /// Bring the texture up to date with the atlas: a new texture when it
    /// changed size, which comes with every row, else the rows written
    /// since the last frame. `false` when the atlas is larger than a
    /// texture can be.
    pub(super) fn upload(&mut self, atlas: &AtlasRows) -> bool {
        let (width, height) = atlas.size;
        let limit = self.atlas_limit();
        if width > limit || height > limit {
            tracing::error!(width, height, limit, "the atlas is larger than a texture");
            return false;
        }
        let fresh = self
            .atlas
            .as_ref()
            .is_none_or(|kept| kept.size != (width, height));
        if fresh {
            self.atlas = Some(self.atlas_texture(width, height));
            self.rebind();
        }
        let Some(kept) = &self.atlas else {
            return false;
        };
        write_rows(&self.queue, kept, atlas);
        true
    }

    /// A texture for an atlas of `width` × `height`.
    fn atlas_texture(&self, width: u32, height: u32) -> Texture {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("aura atlas"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        Texture {
            texture,
            size: (width, height),
            view,
        }
    }

    /// Bind the shader to the frame's size, the atlas and the picture as
    /// they are now; none until there is an atlas.
    pub(super) fn rebind(&mut self) {
        let Some(atlas) = &self.atlas else {
            self.bind = None;
            return;
        };
        self.bind = Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("aura quads"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: self.frame.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&atlas.view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(self.picture.view()),
                },
            ],
        }));
    }
}

/// Write the atlas's new rows into `kept`, when there are any that fit.
fn write_rows(queue: &wgpu::Queue, kept: &Texture, atlas: &AtlasRows) {
    let (width, height) = atlas.size;
    let rows = atlas.rows();
    if rows.start < rows.end && rows.end <= height {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &kept.texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: rows.start,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &atlas.pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width,
                height: rows.end - rows.start,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// The shader's `Frame`: the target's size, then a `Zoom` per zoom,
/// each its run of instances, scale, offset and clip; a run of none
/// for a zoom the scene doesn't have.
#[allow(clippy::cast_precision_loss)] // window sizes
pub(super) fn frame_uniform(
    (width, height): (u32, u32),
    zooms: &[Option<Zoom>; MOST_ZOOMS],
) -> [u8; FRAME_BYTES] {
    let mut out = [0; FRAME_BYTES];
    let mut put = |at: usize, bytes: [u8; 4]| out[at..at + 4].copy_from_slice(&bytes);
    put(0, (width as f32).to_ne_bytes());
    put(4, (height as f32).to_ne_bytes());
    for (index, zoom) in zooms.iter().enumerate() {
        let Some(zoom) = zoom else {
            continue;
        };
        let at = FRAME_HEAD + index * ZOOM_BYTES;
        let t = zoom.transform();
        put(at, zoom.first.to_ne_bytes());
        put(at + 4, zoom.end.to_ne_bytes());
        let floats = [t.scale[0], t.scale[1], t.offset[0], t.offset[1]];
        for (i, value) in floats.into_iter().enumerate() {
            put(at + 8 + 4 * i, value.to_ne_bytes());
        }
        for (i, edge) in t.clip.into_iter().enumerate() {
            put(at + 32 + 4 * i, edge.to_ne_bytes());
        }
    }
    out
}

/// `quad` as the shader's `Quad`: its corner, its size, its corner in
/// the atlas, its color and how it is filled.
pub(super) fn encode(out: &mut Vec<u8>, quad: &Quad) {
    out.extend_from_slice(&quad.x.to_ne_bytes());
    out.extend_from_slice(&quad.y.to_ne_bytes());
    out.extend_from_slice(&quad.w.to_ne_bytes());
    out.extend_from_slice(&quad.h.to_ne_bytes());
    out.extend_from_slice(&quad.u.to_ne_bytes());
    out.extend_from_slice(&quad.v.to_ne_bytes());
    out.extend_from_slice(&quad.color);
    let kind: u32 = match quad.fill {
        Fill::Solid => 0,
        Fill::Mask => 1,
        Fill::Image => 2,
        Fill::Picture => 3,
    };
    let fill = kind | (u32::from(quad.radius) << 8);
    out.extend_from_slice(&fill.to_ne_bytes());
}

/// Into `runs`, the bytes of `next` to write over `last`, the instances
/// the buffer holds: the whole instances that differ, and those past the
/// end of `last`.
pub(super) fn changed_runs(last: &[u8], next: &[u8], runs: &mut Vec<Range<usize>>) {
    runs.clear();
    let mut add = |start: usize, end: usize| match runs.last_mut() {
        Some(run) if start - run.end <= GAP => run.end = end,
        _ => runs.push(start..end),
    };
    let (last_whole, _) = last.as_chunks::<INSTANCE>();
    let (next_whole, _) = next.as_chunks::<INSTANCE>();
    let pairs = last_whole.iter().zip(next_whole);
    for (at, (was, is)) in pairs.enumerate() {
        if was != is {
            add(at * INSTANCE, (at + 1) * INSTANCE);
        }
    }
    if next.len() > last.len() {
        add(last.len(), next.len());
    }
    if runs.len() > MOST_RUNS {
        let span = runs[0].start..runs[runs.len() - 1].end;
        runs.clear();
        runs.push(span);
    }
}
