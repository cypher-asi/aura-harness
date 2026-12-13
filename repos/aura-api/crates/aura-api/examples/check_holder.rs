//! Operator-only: no HTTP route, no dotenv, no VM or upstream error output.
use std::io::{self, BufRead, Read};
use std::process::ExitCode;

use aura_api::cloud_hubs::{grpc::GrpcBoxd, Boxd, BoxdError};
use aura_api::config::CloudHubConfig;
use aura_hub_client::is_machine_name;

fn main() -> ExitCode {
    match run() {
        Ok(()) => {
            println!("visible-eligible");
            ExitCode::SUCCESS
        }
        Err(reason) => {
            eprintln!("{reason}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), &'static str> {
    let mut line = String::new();
    io::stdin()
        .lock()
        .take(66)
        .read_line(&mut line)
        .map_err(|_| "invalid-input")?;
    let name = line.trim_end_matches(['\r', '\n']);
    if !is_machine_name(name) {
        return Err("invalid-input");
    }
    let config = CloudHubConfig::from_env()
        .map_err(|_| "invalid-config")?
        .ok_or("missing-key")?;
    lookup(&config, name)
}

#[tokio::main(flavor = "current_thread")]
async fn lookup(config: &CloudHubConfig, name: &str) -> Result<(), &'static str> {
    let client = GrpcBoxd::new(config).map_err(|_| "client-error")?;
    check(&client, name).await
}

async fn check(client: &dyn Boxd, name: &str) -> Result<(), &'static str> {
    match client.get(name).await {
        Ok(Some(vm)) if vm.is_build_holder() => Ok(()),
        Ok(Some(_)) => Err("visible-ineligible"),
        Err(BoxdError::PermissionDenied { .. }) => Err("permission-denied"),
        Ok(None) | Err(BoxdError::NotFound { .. }) => Err("absent-or-hidden"),
        Err(_) => Err("lookup-failed"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_api::cloud_hubs::fake::FakeBoxd;

    #[tokio::test]
    async fn only_reads_and_distinguishes_visibility_from_eligibility() {
        let client = FakeBoxd::new();
        let mut vm = FakeBoxd::holder("fixture");
        assert_eq!(check(&client, "fixture").await, Err("absent-or-hidden"));
        client.put_machine(vm.clone());
        assert_eq!(check(&client, "fixture").await, Ok(()));
        vm.shared = true;
        client.put_machine(vm);
        assert_eq!(check(&client, "fixture").await, Err("visible-ineligible"));
        client.fail_next("GetVm", BoxdError::PermissionDenied { op: "GetVm" });
        assert_eq!(check(&client, "fixture").await, Err("permission-denied"));
        client.fail_next(
            "GetVm",
            BoxdError::Failed {
                op: "GetVm",
                why: "private details".into(),
            },
        );
        assert_eq!(check(&client, "fixture").await, Err("lookup-failed"));
        assert_eq!(client.calls(), ["GetVm fixture"; 5]);
    }
}
