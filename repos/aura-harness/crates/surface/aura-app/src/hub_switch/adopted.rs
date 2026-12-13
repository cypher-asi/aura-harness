//! The cloud build this computer's hub adopted for its machines, read
//! from its sidecar without a running hub (`aura cloud activate`): the
//! record members fetch it by, which the cloud hub then runs too.

use std::path::Path;

use aura_engine_cloud::build_cache::{sidecar_path, CachedBuild};
use aura_engine_cloud::snapshots::{binary_digest, cloud_binary_path};

use super::{build_source_of, CloudBuildSource};

/// What to do when there is no adopted build.
const ADOPT_FIRST: &str = "start Aura with cloud on, or flip a coordinator to the cloud, so it \
     adopts a cloud build from the build provider";

/// The adopted cloud build under the cloud home `home`
/// (`AURA_HOME/cloud`), when its sidecar names the build installed there.
///
/// # Errors
/// Why there is none, with what to do.
pub fn adopted_build(home: &Path) -> Result<CloudBuildSource, String> {
    let binary = cloud_binary_path(home);
    let sidecar = sidecar_path(&binary);
    let bytes = std::fs::read(&sidecar)
        .map_err(|_| format!("this computer has adopted no cloud build; {ADOPT_FIRST}"))?;
    let cached: CachedBuild = serde_json::from_slice(&bytes)
        .map_err(|err| format!("{} doesn't read ({err}); {ADOPT_FIRST}", sidecar.display()))?;
    let digest = binary_digest(&binary).map_err(|err| err.to_string())?;
    if cached.build != digest {
        return Err(format!(
            "the adopted record names aura {}, but the cloud build is {digest}; {ADOPT_FIRST}",
            cached.build
        ));
    }
    Ok(build_source_of(&cached))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(build: &str) -> CachedBuild {
        CachedBuild {
            build: build.to_string(),
            commit: "b".repeat(40),
            sha256: "a".repeat(64),
            runner: "aura-builds-inst-r1".into(),
            capability: "c".repeat(64),
            source: Some("provider".into()),
        }
    }

    #[test]
    fn the_adopted_build_is_named_only_when_its_record_matches_the_binary() {
        let home = tempfile::tempdir().expect("tempdir");
        let missing = adopted_build(home.path()).expect_err("nothing adopted");
        assert!(missing.contains("adopted no cloud build"), "{missing}");
        let binary = cloud_binary_path(home.path());
        std::fs::create_dir_all(binary.parent().expect("bin")).expect("mkdir");
        std::fs::write(&binary, b"aura").expect("binary");
        let digest = binary_digest(&binary).expect("digest");
        let write = |cached: &CachedBuild| {
            std::fs::write(
                sidecar_path(&binary),
                serde_json::to_vec(cached).expect("json"),
            )
            .expect("sidecar");
        };
        write(&record("0000000000000000"));
        let stale = adopted_build(home.path()).expect_err("another build");
        assert!(stale.contains("but the cloud build is"), "{stale}");
        write(&record(&digest));
        let named = adopted_build(home.path()).expect("adopted");
        assert_eq!(named.build, digest);
        assert_eq!(named.holder, "aura-builds-inst-r1");
    }
}
