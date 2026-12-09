//! What only an iPhone has: the Keychain the sign-in is kept in, and the
//! Metal layer frames are drawn into.

use aura_mobile::{decode, encode, Session, SessionStore};
use aura_ui_wgpu::Display;
use std::ffi::c_void;

/// The Keychain item the zOS sign-in is kept in.
const SERVICE: &str = "ai.aura.mobile";
const ACCOUNT: &str = "zos-session";

/// The sign-in, in the iOS Keychain.
pub(crate) struct Keychain;

impl Keychain {
    fn entry() -> Option<keyring::Entry> {
        keyring::Entry::new(SERVICE, ACCOUNT).ok()
    }
}

impl SessionStore for Keychain {
    fn load(&self) -> Option<Session> {
        let text = Self::entry()?.get_password().ok()?;
        decode(&text)
    }

    fn save(&self, session: &Session) {
        if let Some(entry) = Self::entry() {
            // A sign-in that can't be kept lasts until the app quits.
            let _ = entry.set_password(&encode(session));
        }
    }

    fn clear(&self) {
        if let Some(entry) = Self::entry() {
            // Nothing kept is nothing to forget.
            let _ = entry.delete_credential();
        }
    }
}

/// A display drawing into the `CAMetalLayer` `layer`, `size` pixels.
///
/// # Safety
/// `layer` is a `CAMetalLayer` that stays alive while the display does:
/// UIKit keeps the view's layer until the host destroys the app.
#[allow(unsafe_code)]
pub(crate) unsafe fn display(layer: *mut c_void, size: (u32, u32)) -> Option<Display> {
    if layer.is_null() {
        return None;
    }
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..wgpu::InstanceDescriptor::default()
    });
    // SAFETY: the caller's contract: a live CAMetalLayer that outlives
    // the surface.
    let surface = unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer))
    }
    .ok()?;
    Display::new(&instance, surface, size).ok()
}
