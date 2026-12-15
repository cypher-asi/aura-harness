//! The C ABI as Swift calls it, on a computer: create, frame, read the
//! controls, act on them, free.

#![allow(unsafe_code, clippy::undocumented_unsafe_blocks)]

use super::*;
use std::ffi::CString;

fn text(value: &str) -> CString {
    CString::new(value).unwrap()
}

/// The controls of `handle`'s last frame, by label.
fn labels(handle: *mut c_void) -> Vec<String> {
    let json = unsafe { aura_controls(handle) };
    let read = unsafe { CStr::from_ptr(json) }
        .to_string_lossy()
        .into_owned();
    unsafe { aura_free_string(json) };
    let controls: serde_json::Value = serde_json::from_str(&read).unwrap();
    controls
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["label"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn swift_drives_the_demo_through_the_abi() {
    let api = text("");
    let handle = unsafe { aura_create(api.as_ptr(), std::ptr::null(), true) };
    assert!(!handle.is_null());
    let frame = || unsafe { aura_frame(handle, 393.0, 852.0, 3.0, 59.0, 0.0, 34.0, 0.0) };
    assert!(frame());
    assert!(!frame(), "nothing new to draw");
    assert_eq!(labels(handle), vec!["Back", "Engineering", "Design"]);
    assert!(!unsafe { aura_attach_layer(handle, std::ptr::null_mut(), 1, 1) });

    assert!(unsafe { aura_activate(handle, text("channel:engineering").as_ptr()) });
    assert!(frame());
    unsafe { aura_set_field(handle, 2, text("from Swift").as_ptr()) };
    unsafe { aura_focus(handle, 2) };
    assert!(unsafe { aura_activate(handle, text("send").as_ptr()) });
    assert!(!unsafe { aura_activate(handle, text("no-such-control").as_ptr()) });
    unsafe { aura_scroll(handle, 20.0) };
    unsafe { aura_set_foreground(handle, true) };
    unsafe { aura_tap(handle, 1.0, 1.0) };
    assert!(frame());
    assert!(labels(handle).contains(&"Send".to_string()));
    unsafe { aura_destroy(handle) };
}

#[test]
fn a_null_handle_is_ignored() {
    let null = std::ptr::null_mut();
    assert!(!unsafe { aura_frame(null, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0) });
    assert!(labels(null).is_empty());
    unsafe { aura_tap(null, 0.0, 0.0) };
    unsafe { aura_destroy(null) };
    unsafe { aura_free_string(std::ptr::null_mut()) };
}
