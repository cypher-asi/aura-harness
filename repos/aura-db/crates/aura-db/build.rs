use sqlx_core::migrate::{resolve_blocking, MigrationType};
use std::{env, error::Error, fs::File, io::Write, path::PathBuf};

// Embed exactly what SQLx's directory source resolves, including its SHA-384
// checksums and transaction modes. No migration files are needed at runtime.
fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=migrations");
    let migrations = resolve_blocking(&PathBuf::from("migrations").canonicalize()?)?;
    let mut out = File::create(PathBuf::from(env::var("OUT_DIR")?).join("migrations.rs"))?;
    writeln!(out, "&[")?;
    for (m, path) in migrations {
        let kind = match m.migration_type {
            MigrationType::Simple => "Simple",
            MigrationType::ReversibleUp => "ReversibleUp",
            MigrationType::ReversibleDown => "ReversibleDown",
        };
        writeln!(
            out,
            "Migration {{ version: {}, description: Cow::Borrowed({:?}),
            migration_type: MigrationType::{kind}, sql: Cow::Borrowed(include_str!({path:?})),
            checksum: Cow::Borrowed(&{:?}), no_tx: {} }},",
            m.version, m.description, m.checksum, m.no_tx
        )?;
    }
    writeln!(out, "]")?;
    Ok(())
}
