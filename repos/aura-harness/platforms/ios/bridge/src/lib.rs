//! `aura-ios`: the C ABI the iPhone host (`platforms/ios/Aura/App.swift`,
//! declared in `Aura/Bridge.h`) calls to run the phone app.
//!
//! Every function takes the handle [`aura_create`] returned, on the main
//! thread, until [`aura_destroy`]; strings are NUL-terminated UTF-8 that
//! Swift keeps alive for the call. A null handle is ignored. Pointers are
//! turned into Rust here and nowhere else; everything else is the safe
//! [`Host`].

pub mod host;
#[cfg(target_os = "ios")]
mod ios;

pub use host::{Host, Origins};

// Named only for the iPhone's TLS roots (Cargo.toml); no code calls it.
#[cfg(target_os = "ios")]
use reqwest as _;

use std::ffi::{c_char, c_void, CStr, CString};
use zui::{Edges, Point, Size};

/// The handle, or `None` for null.
///
/// # Safety
/// `handle` is null or came from [`aura_create`] and was not destroyed,
/// and no other reference to it is alive: Swift calls on one thread.
#[allow(unsafe_code)]
unsafe fn host<'a>(handle: *mut c_void) -> Option<&'a mut Host> {
    // SAFETY: the caller's contract above.
    unsafe { handle.cast::<Host>().as_mut() }
}

/// `text` as a Rust string; empty for null.
///
/// # Safety
/// `text` is null or a NUL-terminated string alive for the call.
#[allow(unsafe_code)]
unsafe fn string(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: the caller's contract above.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

/// Start the app against the aura-api at `api` (null or empty is
/// `https://api.aura.ai`), signed in with zID at the zauth at `zauth`
/// (null or empty is `https://zauth.zero.tech`), or the demo. Free it
/// with [`aura_destroy`].
///
/// # Safety
/// `api` and `zauth` are each null or a NUL-terminated string.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_create(
    api: *const c_char,
    zauth: *const c_char,
    demo: bool,
) -> *mut c_void {
    // SAFETY: the caller's contract.
    let (api, zauth) = unsafe { (string(api), string(zauth)) };
    #[cfg(target_os = "ios")]
    let store: Box<dyn aura_mobile::SessionStore> = Box::new(ios::Keychain);
    #[cfg(not(target_os = "ios"))]
    let store: Box<dyn aura_mobile::SessionStore> = Box::new(aura_mobile::MemoryStore::default());
    let origins = Origins {
        api: &api,
        zauth: &zauth,
    };
    Box::into_raw(Box::new(Host::new(&origins, demo, store))).cast()
}

/// Draw into the `CAMetalLayer` `layer`, `width` by `height` pixels.
/// Whether it could; elsewhere than iOS it never can.
///
/// # Safety
/// `handle` as everywhere; `layer` is a `CAMetalLayer` that UIKit keeps
/// alive until [`aura_destroy`].
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_attach_layer(
    handle: *mut c_void,
    layer: *mut c_void,
    width: u32,
    height: u32,
) -> bool {
    // SAFETY: the caller's contract.
    let Some(host) = (unsafe { host(handle) }) else {
        return false;
    };
    #[cfg(target_os = "ios")]
    {
        // SAFETY: the caller's contract on `layer`.
        match unsafe { ios::display(layer, (width, height)) } {
            Some(display) => {
                host.attach(display);
                true
            }
            None => false,
        }
    }
    #[cfg(not(target_os = "ios"))]
    {
        let _ = (host, layer, width, height);
        false
    }
}

/// Free the app.
///
/// # Safety
/// `handle` came from [`aura_create`] and is not used again.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_destroy(handle: *mut c_void) {
    if !handle.is_null() {
        // SAFETY: the caller's contract: it is ours and used no more.
        drop(unsafe { Box::from_raw(handle.cast::<Host>()) });
    }
}

/// A frame of `width` by `height` points at `scale`, clear of the safe
/// area and keyboard insets, when one is due; whether one was drawn, so
/// the controls ([`aura_controls`]) may have moved.
///
/// # Safety
/// `handle` as everywhere.
#[no_mangle]
#[allow(unsafe_code, clippy::too_many_arguments)]
pub unsafe extern "C" fn aura_frame(
    handle: *mut c_void,
    width: f32,
    height: f32,
    scale: f32,
    top: f32,
    right: f32,
    bottom: f32,
    left: f32,
) -> bool {
    // SAFETY: the caller's contract.
    let Some(host) = (unsafe { host(handle) }) else {
        return false;
    };
    let insets = Edges {
        top,
        right,
        bottom,
        left,
    };
    host.frame(Size::new(width, height), scale, insets)
}

/// The controls of the last frame as JSON; free it with
/// [`aura_free_string`].
///
/// # Safety
/// `handle` as everywhere.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_controls(handle: *mut c_void) -> *mut c_char {
    // SAFETY: the caller's contract.
    let json = unsafe { host(handle) }.map_or_else(|| "[]".to_string(), |h| h.controls());
    CString::new(json).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Free a string this library returned.
///
/// # Safety
/// `text` came from [`aura_controls`] and is not used again, or is null.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_free_string(text: *mut c_char) {
    if !text.is_null() {
        // SAFETY: the caller's contract: it is ours and used no more.
        drop(unsafe { CString::from_raw(text) });
    }
}

/// A tap at (`x`, `y`) points, where no control of the host is.
///
/// # Safety
/// `handle` as everywhere.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_tap(handle: *mut c_void, x: f32, y: f32) {
    // SAFETY: the caller's contract.
    if let Some(host) = unsafe { host(handle) } {
        host.tap(Point::new(x, y));
    }
}

/// The host's control keyed `key` was used; whether it named one.
///
/// # Safety
/// `handle` as everywhere; `key` a NUL-terminated string.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_activate(handle: *mut c_void, key: *const c_char) -> bool {
    // SAFETY: the caller's contract.
    let key = unsafe { string(key) };
    // SAFETY: the caller's contract.
    unsafe { host(handle) }.is_some_and(|host| host.activate(&key))
}

/// The host's text field `field` (0 email, 1 password, 2 message) holds
/// `text` now.
///
/// # Safety
/// `handle` as everywhere; `text` a NUL-terminated string.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_set_field(handle: *mut c_void, field: i32, text: *const c_char) {
    // SAFETY: the caller's contract.
    let text = unsafe { string(text) };
    // SAFETY: the caller's contract.
    if let (Some(host), Some(field)) = (unsafe { host(handle) }, host::field(field)) {
        host.set_field(field, &text);
    }
}

/// The keyboard is in field `field`, or in none for any other number.
///
/// # Safety
/// `handle` as everywhere.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_focus(handle: *mut c_void, field: i32) {
    // SAFETY: the caller's contract.
    if let Some(host) = unsafe { host(handle) } {
        host.focus(host::field(field));
    }
}

/// The timeline dragged by `dy` points; positive shows older entries.
///
/// # Safety
/// `handle` as everywhere.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_scroll(handle: *mut c_void, dy: f32) {
    // SAFETY: the caller's contract.
    if let Some(host) = unsafe { host(handle) } {
        host.scroll(dy);
    }
}

/// The app came to the front (`true`) or went to the back.
///
/// # Safety
/// `handle` as everywhere.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn aura_set_foreground(handle: *mut c_void, foreground: bool) {
    // SAFETY: the caller's contract.
    if let Some(host) = unsafe { host(handle) } {
        host.set_foreground(foreground);
    }
}

// `workspace-hack` is here only to unify dependency features
// (cargo-hakari); no code names it.
use workspace_hack as _;

#[cfg(test)]
mod tests;
