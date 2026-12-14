//! Private publisher-side registration. No database, VM writes or HTTP route.
use aura_api::blob::BlobStore;
use aura_api::cloud_hubs::{grpc::GrpcBoxd, release};
use aura_api::config::{BlobConfig, CloudHubConfig};
use sha2::{Digest, Sha256};
use std::io::{self, IsTerminal, Read};

// Hash the approved unpacked artifact, never execute it in the publisher.
fn verify(mut file: impl Read, pin: &str, build: &str) -> Result<(), &'static str> {
    let mut sha = Sha256::new();
    let mut id = blake3::Hasher::new();
    let mut buf = [0; 8192];
    let mut total = 0;
    loop {
        let n = file.read(&mut buf).map_err(|_| "cannot read artifact")?;
        if n == 0 {
            break;
        }
        total += n;
        if total > 512 * 1024 * 1024 {
            return Err("oversized artifact");
        }
        sha.update(&buf[..n]);
        id.update(&buf[..n]);
    }
    if total == 0 || hex::encode(sha.finalize()) != pin || &id.finalize().to_hex()[..16] != build {
        return Err("artifact does not match approved release");
    }
    Ok(())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), &'static str> {
    let mut args = std::env::args().skip(1);
    let (Some(commit), Some(pin), Some(path), None) =
        (args.next(), args.next(), args.next(), args.next())
    else {
        return Err("expected approved commit, executable SHA-256 and artifact path");
    };
    if io::stdin().is_terminal() {
        return Err("expected private publisher input on stdin");
    }
    let mut receipt = Vec::new();
    io::stdin()
        .lock()
        .take(release::MAX_RECEIPT as u64 + 1)
        .read_to_end(&mut receipt)
        .map_err(|_| "cannot read receipt")?;
    let source = release::checked(&receipt, &pin).ok_or("invalid receipt")?;
    let file = std::fs::File::open(path).map_err(|_| "cannot open artifact")?;
    verify(file, &pin, &source.build)?;
    let storage = BlobConfig::from_env()
        .ok()
        .flatten()
        .ok_or("private store not configured")?;
    let config = CloudHubConfig::from_env()
        .ok()
        .flatten()
        .ok_or("cloud provider not configured")?;
    let store = BlobStore::new(&storage).map_err(|_| "private store unavailable")?;
    let boxd = GrpcBoxd::new(&config).map_err(|_| "cloud provider unavailable")?;
    release::stage(&store, &boxd, &receipt, &commit, &pin).await?;
    println!("Private fleet receipt registered. No grants issued.");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_digests_must_match_the_same_artifact() {
        let bytes = b"fixture".as_slice();
        let pin = hex::encode(Sha256::digest(bytes));
        let hash = blake3::hash(bytes).to_hex();
        assert!(verify(bytes, &pin, &hash[..16]).is_ok());
        assert!(verify(bytes, &pin, &"0".repeat(16)).is_err());
        assert!(verify(bytes, &"0".repeat(64), &hash[..16]).is_err());
        assert!(verify(&b"changed"[..], &pin, &hash[..16]).is_err());
    }
}
