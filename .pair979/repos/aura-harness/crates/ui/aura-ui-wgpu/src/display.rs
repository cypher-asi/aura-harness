//! [`Display`]: a renderer drawing into a window's surface (the preview's
//! winit window, the iPhone's Metal layer).

use crate::fonts::Fonts;
use crate::gpu::Renderer;
use crate::offscreen::{device, RenderError};
use zui::{Color, DisplayList};

/// Draws frames into a surface and shows them.
pub struct Display {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    /// The format frames are drawn in: the surface's, seen without sRGB
    /// encoding, so colours are written as they are given
    view: wgpu::TextureFormat,
    renderer: Renderer,
}

impl Display {
    /// Draw into `surface`, made by `instance`, `size` pixels.
    ///
    /// # Errors
    /// [`RenderError`] when no adapter can draw to it, or it has no 8-bit
    /// format.
    pub fn new(
        instance: &wgpu::Instance,
        surface: wgpu::Surface<'static>,
        size: (u32, u32),
    ) -> Result<Self, RenderError> {
        let (adapter, device, queue) = device(instance, Some(&surface))?;
        let capabilities = surface.get_capabilities(&adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .filter(|f| {
                matches!(
                    f.remove_srgb_suffix(),
                    wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
                )
            })
            .min_by_key(wgpu::TextureFormat::is_srgb)
            .ok_or_else(|| RenderError::NoDevice("the surface has no 8-bit format".into()))?;
        let view = format.remove_srgb_suffix();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.0.max(1),
            height: size.1.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 1,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            view_formats: if view == format {
                Vec::new()
            } else {
                vec![view]
            },
        };
        surface.configure(&device, &config);
        Ok(Self {
            surface,
            config,
            view,
            renderer: Renderer::new(device, queue, view),
        })
    }

    /// The surface is `size` pixels now.
    pub fn resize(&mut self, size: (u32, u32)) {
        let size = (size.0.max(1), size.1.max(1));
        if size != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = size;
            self.surface.configure(self.renderer.device(), &self.config);
        }
    }

    /// Draw `list` at `scale` pixels a point over `clear`, and show it.
    /// `false` when the surface gave no frame this time; the next one
    /// will.
    ///
    /// # Errors
    /// [`RenderError::NoDevice`] when the surface is gone for good.
    pub fn draw(
        &mut self,
        fonts: &Fonts,
        list: &DisplayList,
        scale: f32,
        clear: Color,
    ) -> Result<bool, RenderError> {
        let frame = match self.surface.get_current_texture() {
            Ok(frame) => frame,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(self.renderer.device(), &self.config);
                return Ok(false);
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(false),
            Err(error) => return Err(RenderError::NoDevice(error.to_string())),
        };
        let view = frame.texture.create_view(&wgpu::TextureViewDescriptor {
            format: Some(self.view),
            ..wgpu::TextureViewDescriptor::default()
        });
        let size = (self.config.width, self.config.height);
        self.renderer.draw(fonts, list, &view, size, scale, clear);
        let stale = frame.suboptimal;
        frame.present();
        if stale {
            self.surface.configure(self.renderer.device(), &self.config);
        }
        Ok(true)
    }
}
