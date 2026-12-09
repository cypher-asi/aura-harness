//! `--screenshot`: the demo's screens drawn offscreen into PNG files,
//! with no window, at an iPhone's size and scale.

use aura_mobile::{App, MemoryStore, Options};
use aura_ui_wgpu::{png, Fonts, Offscreen};
use zui::{Edges, Size};

/// An iPhone 15's screen in points, its scale, and its safe area.
const PHONE: Size = Size { w: 393.0, h: 852.0 };
const SCALE: f32 = 3.0;
const SAFE: Edges = Edges {
    top: 59.0,
    right: 0.0,
    bottom: 34.0,
    left: 0.0,
};

/// Draw the demo's channel list and a channel into `path` (the list)
/// and `path` with `-channel` before its extension.
pub(crate) fn run(options: &Options, path: &str) -> Result<(), String> {
    let options = Options {
        demo: true,
        ..options.clone()
    };
    let mut app = App::new(&options, Box::new(MemoryStore::default()));
    let fonts = Fonts::new();
    let mut gpu = Offscreen::new().map_err(|e| e.to_string())?;
    write(&mut app, &mut gpu, &fonts, path)?;
    app.activate("channel:engineering");
    let channel = match path.rsplit_once('.') {
        Some((stem, extension)) => format!("{stem}-channel.{extension}"),
        None => format!("{path}-channel"),
    };
    write(&mut app, &mut gpu, &fonts, &channel)
}

fn write(app: &mut App, gpu: &mut Offscreen, fonts: &Fonts, path: &str) -> Result<(), String> {
    let list = app.render(PHONE, SAFE, fonts).list.clone();
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let size = ((PHONE.w * SCALE) as u32, (PHONE.h * SCALE) as u32);
    let pixels = gpu
        .read(fonts, &list, size, SCALE, app.background())
        .map_err(|e| e.to_string())?;
    std::fs::write(path, png(size.0, size.1, &pixels)).map_err(|e| format!("{path}: {e}"))?;
    println!("wrote {path} ({} x {})", size.0, size.1);
    Ok(())
}
