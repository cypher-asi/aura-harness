//! UIKit owns the layer and calls this ABI only on the main thread.
//! Native pointer handling is confined to this crate.
#![cfg(target_os = "ios")]
use aura_mobile::{view::View, App, Field, Tap};
use aura_ui_wgpu::gpu::Gpu;
use serde_json::{json, Value};
use std::ffi::{c_char, c_void, CStr, CString};

struct Host {
    gpu: Gpu,
    view: View,
    app: App,
    dirty: bool,
    size: (u32, u32, f32),
}

unsafe fn host<'a>(p: *mut c_void) -> Option<&'a mut Host> {
    // SAFETY: the controller owns exactly one handle between create and destroy.
    unsafe { p.cast::<Host>().as_mut() }
}
unsafe fn string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: Swift passes a NUL-terminated string valid for this call.
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

#[no_mangle]
pub unsafe extern "C" fn aura_create(
    layer: *mut c_void,
    origin: *const c_char,
    preview: bool,
) -> *mut c_void {
    if layer.is_null() {
        return std::ptr::null_mut();
    }
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
        backends: wgpu::Backends::METAL,
        ..Default::default()
    });
    // SAFETY: UIKit retains this CAMetalLayer until after aura_destroy.
    let surface = unsafe {
        instance.create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CoreAnimationLayer(layer))
    };
    let gpu = surface
        .ok()
        .and_then(|s| Gpu::from_surface(&instance, s, 1, 1).ok());
    let Some(gpu) = gpu else {
        return std::ptr::null_mut();
    };
    let app = if cfg!(all(debug_assertions, target_abi = "sim")) && preview {
        App::preview()
    } else {
        App::new(unsafe { string(origin) }, false)
    };
    Box::into_raw(Box::new(Host {
        gpu,
        app,
        view: View::default(),
        dirty: true,
        size: (0, 0, 0.),
    }))
    .cast()
}

#[no_mangle]
pub unsafe extern "C" fn aura_suspend(p: *mut c_void) {
    if let Some(h) = unsafe { host(p) } {
        h.app.flush(true);
    }
}

#[no_mangle]
pub unsafe extern "C" fn aura_destroy(p: *mut c_void) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p.cast::<Host>()) });
    }
}

#[no_mangle]
pub unsafe extern "C" fn aura_draw(p: *mut c_void, w: u32, h: u32, scale: f32, force: bool) -> i32 {
    let Some(host) = (unsafe { host(p) }) else {
        return -1;
    };
    let updated = host.app.poll();
    if w == 0 || h == 0 || (!updated && !force && !host.dirty && host.size == (w, h, scale)) {
        return 0;
    }
    host.dirty = false;
    host.size = (w, h, scale);
    match host
        .view
        .paint(&host.app, &mut host.gpu, w, h, scale, false)
    {
        Ok(()) => 1,
        Err(_) => {
            host.dirty = true;
            -1
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn aura_activate(p: *mut c_void, index: usize) {
    let Some(h) = (unsafe { host(p) }) else {
        return;
    };
    if let Some(c) = h.view.controls.get(index) {
        h.app.activate(c.action.clone());
        h.dirty = true;
    }
}

#[no_mangle]
pub unsafe extern "C" fn aura_edit(p: *mut c_void, index: usize, text: *const c_char) {
    let Some(h) = (unsafe { host(p) }) else {
        return;
    };
    if let Some(Tap::Field(f)) = h.view.controls.get(index).map(|c| &c.action) {
        h.app.edit(*f, unsafe { string(text) });
        h.dirty = true;
    }
}
#[no_mangle]
pub unsafe extern "C" fn aura_scroll(p: *mut c_void, dy: f32) {
    if let Some(h) = unsafe { host(p) } {
        h.app.scroll = (h.app.scroll + dy * h.view.scroll_sign).clamp(0., h.view.scroll_limit);
        h.dirty = true;
    }
}
#[no_mangle]
pub unsafe extern "C" fn aura_controls(p: *mut c_void) -> *mut c_char {
    let Some(h) = (unsafe { host(p) }) else {
        return std::ptr::null_mut();
    };
    let mut controls: Vec<Value> = h
        .view
        .controls
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let r = c.rect;
            let mut row = json!({"i":i,"label":c.label,"frame":[r.x,r.y,r.w,r.h]});
            if matches!(c.action, Tap::Attach) {
                row["picker"] = json!(true);
            }
            if let Tap::Link(ref url) = c.action {
                row["url"] = json!(url);
            }
            if let Tap::Field(f) = c.action {
                row["field"] = json!(match f {
                    Field::Origin => "origin",
                    Field::Email => "email",
                    Field::Password => "password",
                    Field::Composer => "composer",
                    Field::Search => "search",
                    Field::ChannelTitle => "channelTitle",
                    Field::ChannelSlug => "channelSlug",
                    Field::PlanText => "planText",
                    Field::QueueEdit => "queueEdit",
                });
                // The password stays in the secure native field until login.
                if f != Field::Password {
                    row["value"] = json!(h.app.value(f));
                }
            }
            row
        })
        .collect();
    controls.extend(
        h.view
            .reading
            .iter()
            .map(|r| json!({"label":r.text,"frame":[r.rect.x,r.rect.y,r.rect.w,r.rect.h]})),
    );
    CString::new(json!(controls).to_string()).map_or(std::ptr::null_mut(), CString::into_raw)
}
#[no_mangle]
pub unsafe extern "C" fn aura_free_string(p: *mut c_char) {
    if !p.is_null() {
        drop(unsafe { CString::from_raw(p) });
    }
}

#[no_mangle]
pub unsafe extern "C" fn aura_attach(
    p: *mut c_void,
    name: *const c_char,
    mime: *const c_char,
    data: *const u8,
    len: usize,
) {
    if let Some(h) = unsafe { host(p) } {
        if len > 10 * 1024 * 1024 {
            h.app.notice = "File exceeds the 10 MiB message limit.".into();
        } else if !data.is_null() || len == 0 {
            let bytes = if len == 0 {
                &[]
            } else {
                unsafe { std::slice::from_raw_parts(data, len) }
            };
            h.app
                .attach(&unsafe { string(name) }, &unsafe { string(mime) }, bytes);
        }
        h.dirty = true;
    }
}
