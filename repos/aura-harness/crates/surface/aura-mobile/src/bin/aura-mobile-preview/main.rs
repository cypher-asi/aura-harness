//! `aura-mobile-preview`: the phone app in a phone-sized window, on a
//! computer, drawn by the same renderer the iPhone uses.
//!
//! ```sh
//! cargo run -p aura-mobile --bin aura-mobile-preview -- --demo
//! cargo run -p aura-mobile --bin aura-mobile-preview -- --api http://127.0.0.1:8080
//! cargo run -p aura-mobile --bin aura-mobile-preview -- --demo --screenshot phone.png
//! ```
//!
//! `--api` (else `AURA_API_URL`, else `https://api.aura.ai`) is the
//! aura-api it links through, signed in with zID at zauth
//! (`https://zauth.zero.tech`); `--demo` shows a fixture with no network;
//! `--screenshot` draws the demo's screens offscreen into PNG files and
//! exits, with no window.

#[cfg(not(target_os = "ios"))]
mod screenshot;
#[cfg(not(target_os = "ios"))]
mod window;

use std::process::ExitCode;

/// What the command line asks for.
#[derive(Debug, Default)]
struct Args {
    demo: bool,
    api: Option<String>,
    screenshot: Option<String>,
}

fn args() -> Result<Args, String> {
    let mut args = Args::default();
    let mut words = std::env::args().skip(1);
    while let Some(word) = words.next() {
        match word.as_str() {
            "--demo" => args.demo = true,
            "--api" => args.api = Some(words.next().ok_or("--api needs a URL")?),
            "--screenshot" => {
                args.screenshot = Some(words.next().ok_or("--screenshot needs a file")?);
            }
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(args)
}

fn options(args: &Args) -> aura_mobile::Options {
    let api = args
        .api
        .clone()
        .or_else(|| std::env::var("AURA_API_URL").ok())
        .unwrap_or_else(|| aura_mobile::DEFAULT_API.to_string());
    aura_mobile::Options {
        api,
        zauth: aura_mobile::ZAUTH_URL.to_string(),
        demo: args.demo,
        native_fields: false,
    }
}

#[cfg(not(target_os = "ios"))]
fn main() -> ExitCode {
    let args = match args() {
        Ok(args) => args,
        Err(error) => {
            eprintln!("aura-mobile-preview: {error}");
            return ExitCode::from(2);
        }
    };
    let options = options(&args);
    let result = match &args.screenshot {
        Some(path) => screenshot::run(&options, path),
        None => window::run(&options),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("aura-mobile-preview: {error}");
            ExitCode::FAILURE
        }
    }
}

/// The preview is for computers; on an iPhone the app is the UIKit host.
#[cfg(target_os = "ios")]
fn main() -> ExitCode {
    let _ = (args, options);
    ExitCode::FAILURE
}
