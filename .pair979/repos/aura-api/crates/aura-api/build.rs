//! Compiles boxd's `api.proto` into the gRPC client `cloud_hubs::grpc`
//! uses. `protox` is a pure-Rust protobuf compiler, so building needs no
//! `protoc` install (none on Vercel's builders).
//!
//! The proto is read by path from the harness's vendored copy, so the
//! repository keeps one copy, refreshed by the harness's
//! `scripts/update_boxd_proto.sh`. aura-api depends on no harness crate:
//! only this file is shared.

const PROTO_DIR: &str = "../../../aura-harness/crates/engine/aura-engine-cloud/proto";
const PROTO: &str =
    "../../../aura-harness/crates/engine/aura-engine-cloud/proto/boxd/api/v1/api.proto";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed={PROTO}");
    let descriptors = protox::compile([PROTO], [PROTO_DIR])?;
    tonic_build::configure()
        .build_client(true)
        .build_server(false)
        // The generated Debug would print the write-only secret value.
        .skip_debug(".boxd.api.v1.SetVarRequest")
        .compile_fds(descriptors)?;
    Ok(())
}
