//! Launch only the shared native client on a development computer.
#[cfg(not(target_os = "ios"))]
fn main() -> anyhow::Result<()> {
    let demo = std::env::args().skip(1).any(|arg| arg == "--demo");
    aura_mobile::desktop::run(true, false, demo, None)
}
#[cfg(target_os = "ios")]
fn main() {}
