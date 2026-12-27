//! From aura-api: AURA_TEST_NODE=/absolute/path/to/aura cargo test -p aura-api
//! --lib local_node:: -- --ignored. Use the matching Linux harness build.
use super::*;
use crate::cloud_hubs::ExecOut;
use sha2::{Digest, Sha256};
use std::io::Write;
use std::net::{Ipv4Addr, TcpListener};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

struct Guest {
    disk: Arc<tempfile::TempDir>,
    ip: Ipv4Addr,
    group: OnceLock<u32>,
}

impl Drop for Guest {
    fn drop(&mut self) {
        // GNU timeout leads a separate process group, including the nohup child.
        if let Some(group) = self.group.get() {
            let _ = Command::new("/bin/kill")
                .args(["-KILL", "--", &format!("-{group}")])
                .status();
        }
    }
}

impl Guest {
    fn new(disk: Arc<tempfile::TempDir>) -> Self {
        // Keep port 8080 so the production receipt check runs unchanged.
        let [a, b, c] = ring::rand::generate::<[u8; 3]>(&ring::rand::SystemRandom::new())
            .unwrap()
            .expose();
        let ip = Ipv4Addr::new(127, a, b, c);
        TcpListener::bind((ip, 8080)).expect("free private loopback address");
        Self {
            disk,
            ip,
            group: OnceLock::new(),
        }
    }

    fn run(&self, script: &str, input: &[u8], limit: Duration) -> ExecOut {
        let ip = self.ip.to_string();
        // The isolated guest has no system manager. Interpret the generated
        // unit's fixed environment and workload, never invoke host sudo.
        let mut script = script.to_owned();
        if let Some((prefix, unit)) = script.split_once("attempts=8\n") {
            let env = unit
                .lines()
                .find_map(|line| line.strip_prefix("Environment=AURA_LISTEN_ADDR="))
                .unwrap();
            let (_, ready) = unit.split_once("\nAURA_UNIT\n").unwrap();
            script = format!("{prefix}attempts=8\nexport AURA_LISTEN_ADDR={env}\nnohup /usr/local/bin/aura run --ui none </dev/null >/var/lib/aura/node.log 2>&1 &\n{ready}")
                .replace("systemctl is-active --quiet aura-node.service", "true");
        }
        let script = script
            .replace("sudo -n install -d", "install -d")
            .replace("0.0.0.0:8080", &format!("{ip}:8080"))
            .replace("127.0.0.1:8080", &format!("{ip}:8080"))
            .replace("/usr/local/bin/aura", "./aura")
            .replace("/var/lib/aura", "$HOME/data")
            .replace("/workspace", "$HOME/workspace");
        let mut child = Command::new("/usr/bin/timeout")
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .env("HOME", self.disk.path())
            .current_dir(self.disk.path())
            .args(["-k", "1", &limit.as_secs().to_string(), "sh", "-c", &script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        if script.contains("nohup") {
            self.group.set(child.id()).unwrap();
        }
        child.stdin.take().unwrap().write_all(input).unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(out.status.success(), "guest command failed: {}", out.status);
        ExecOut {
            exit_code: 0,
            stdout: out.stdout,
            stderr: vec![],
        }
    }

    fn processes(&self, token: &str) -> Vec<u8> {
        self.run("curl -q -sS --max-time 2 -H @- -o /dev/null -w '%{http_code}' http://127.0.0.1:8080/v1/processes",
            format!("Authorization: Bearer {token}\n").as_bytes(), Duration::from_secs(3)).stdout
    }
}

#[test]
#[ignore = "requires AURA_TEST_NODE, Linux loopback, curl and GNU timeout; no Boxd"]
fn restore_claims_before_process_access_even_after_snapshot_restart() {
    let disk = Arc::new(tempfile::tempdir_in("/tmp").unwrap());
    let binary = std::fs::canonicalize(std::env::var_os("AURA_TEST_NODE").unwrap()).unwrap();
    std::os::unix::fs::symlink(&binary, disk.path().join("aura")).unwrap();
    for dir in ["data", "workspace"] {
        std::fs::create_dir(disk.path().join(dir)).unwrap();
    }
    let bytes = std::fs::read(binary).unwrap();
    let build = blake3::hash(&bytes).to_hex()[..16].to_owned();
    let sha = hex::encode(Sha256::digest(bytes));
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let mut previous = String::from("not-claimed");
    // Two independent allocations. The second inherits disk (including a stale
    // claim socket), never a running process or a provider claim reply.
    for _ in 0..2 {
        let mut f = Fixture::new();
        f.image.build.clone_from(&build);
        f.image.sha256.clone_from(&sha);
        f.slot = f
            .account
            .slot(&"d".repeat(64), "desktop", &f.image)
            .unwrap();
        let guest = Arc::new(Guest::new(disk.clone()));
        let local = guest.clone();
        let stale = previous.clone();
        f.boxd.state().guest_exec = Some(Arc::new(move |command, stdin, limit| {
            if command.ends_with("node claim --stdin") {
                assert_eq!(local.processes(&stale), b"503");
            }
            local.run(command, stdin, limit)
        }));
        let receipt = runtime.block_on(f.restore()).unwrap();
        assert_eq!(f.boxd.calls().last().unwrap(), "RetainClaimed fake:1");
        assert_eq!(guest.processes(&previous), b"401");
        previous = receipt["node_token"].as_str().unwrap().to_owned();
        assert_eq!(guest.processes(&previous), b"200");
    }
}
