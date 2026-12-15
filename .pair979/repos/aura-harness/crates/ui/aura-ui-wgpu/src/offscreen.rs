//! [`device`] and [`Offscreen`]: a GPU to draw with, and drawing into a
//! texture to read the pixels back (tests, screenshots).

use crate::fonts::Fonts;
use crate::gpu::Renderer;
use zui::{Color, DisplayList};

/// Why there is nothing to draw with.
#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    /// No adapter answered.
    #[error("no graphics adapter: {0}")]
    NoAdapter(String),
    /// The adapter would not open a device.
    #[error("the graphics device did not open: {0}")]
    NoDevice(String),
    /// The pixels could not be read back.
    #[error("reading the frame back failed: {0}")]
    Readback(String),
}

/// A device and queue on the adapter the environment asks for
/// (`WGPU_POWER_PREF`), else the one drawing least power, able to draw
/// to `surface` when there is one.
///
/// # Errors
/// [`RenderError`] when there is no adapter or it opens no device.
pub fn device(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface<'_>>,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), RenderError> {
    let power = wgpu::PowerPreference::from_env().unwrap_or(wgpu::PowerPreference::LowPower);
    let adapter =
        futures::executor::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: power,
            force_fallback_adapter: false,
            compatible_surface: surface,
        }))
        .map_err(|error| RenderError::NoAdapter(error.to_string()))?;
    let limits = wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let (device, queue) =
        futures::executor::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("aura-ui-wgpu"),
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..wgpu::DeviceDescriptor::default()
        }))
        .map_err(|error| RenderError::NoDevice(error.to_string()))?;
    Ok((adapter, device, queue))
}

/// A renderer drawing into a texture it reads back.
pub struct Offscreen {
    renderer: Renderer,
    name: String,
}

impl Offscreen {
    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

    /// On the default adapter.
    ///
    /// # Errors
    /// [`RenderError`] when there is none.
    pub fn new() -> Result<Self, RenderError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::from_env_or_default());
        let (adapter, device, queue) = device(&instance, None)?;
        let info = adapter.get_info();
        Ok(Self {
            renderer: Renderer::new(device, queue, Self::FORMAT),
            name: format!("{} ({:?})", info.name, info.backend),
        })
    }

    /// The adapter it draws on.
    #[must_use]
    pub fn adapter_name(&self) -> &str {
        &self.name
    }

    /// `list` drawn at `size` pixels and `scale` pixels a point over
    /// `clear`, as RGBA rows from the top.
    ///
    /// # Errors
    /// [`RenderError::Readback`] when the GPU doesn't hand the pixels back.
    pub fn read(
        &mut self,
        fonts: &Fonts,
        list: &DisplayList,
        size: (u32, u32),
        scale: f32,
        clear: Color,
    ) -> Result<Vec<u8>, RenderError> {
        let (width, height) = (size.0.max(1), size.1.max(1));
        let texture = self.target(width, height);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.renderer
            .draw(fonts, list, &view, (width, height), scale, clear);
        // Rows of a copy start on multiples of 256 bytes.
        let stride = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.copy(&texture, stride, (width, height));
        self.mapped(&buffer, stride, width)
    }

    fn target(&self, width: u32, height: u32) -> wgpu::Texture {
        self.renderer
            .device()
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("aura-ui-wgpu offscreen"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: Self::FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            })
    }

    /// `texture` copied into a new buffer, `stride` bytes a row.
    fn copy(
        &self,
        texture: &wgpu::Texture,
        stride: u32,
        (width, height): (u32, u32),
    ) -> wgpu::Buffer {
        let device = self.renderer.device();
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("aura-ui-wgpu readback"),
            size: u64::from(stride) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        self.renderer.queue().submit([encoder.finish()]);
        buffer
    }

    /// Wait for `buffer` and take its rows without their padding.
    fn mapped(
        &self,
        buffer: &wgpu::Buffer,
        stride: u32,
        width: u32,
    ) -> Result<Vec<u8>, RenderError> {
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer
            .slice(..)
            .map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
        self.renderer
            .device()
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| RenderError::Readback(error.to_string()))?;
        receiver
            .recv()
            .map_err(|error| RenderError::Readback(error.to_string()))?
            .map_err(|error| RenderError::Readback(error.to_string()))?;
        let mapped = buffer.slice(..).get_mapped_range();
        let row = (width * 4) as usize;
        let mut pixels = Vec::with_capacity(mapped.len());
        for line in mapped.chunks_exact(stride as usize) {
            pixels.extend_from_slice(line.get(..row).unwrap_or(line));
        }
        Ok(pixels)
    }
}
