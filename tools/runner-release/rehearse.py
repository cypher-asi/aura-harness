"""Rehearse enrollment, then transfer and rollback on disposable local fixtures.

Requires PostgreSQL tools, Rust and Git on PATH. No production mode.
"""

import os
from pathlib import Path
import shlex
import subprocess
import tempfile
from urllib.parse import quote


ROOT = Path(__file__).resolve().parents[2]


def test(env, workspace, package, *filters):
    target = Path(env.get("REHEARSAL_CACHE_ROOT", ROOT / "repos")) / workspace / "target"
    env = dict(env, CARGO_TARGET_DIR=str(target), CARGO_BUILD_BUILD_DIR=str(target),
               GOCACHE=str(target / "go-build-cache"))
    command = ["cargo", "test", "--locked", "-p", package, "--test", "it", "--",
               *filters, "--test-threads=1"]
    result = subprocess.run(command, cwd=ROOT / "repos" / workspace, env=env,
                            text=True, stdout=subprocess.PIPE)
    print(result.stdout, flush=True)
    result.check_returncode()
    for name in filters:
        if not any(line.startswith("test ") and name in line and line.endswith(" ... ok")
                   for line in result.stdout.splitlines()):
            raise SystemExit(f"No passing test for {name}")


def rehearse():
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(("PG", "AURA_", "BOXD_", "GITHUB_", "GH_", "GIT_"))
           and key != "DATABASE_URL"}
    # The renewal fixture explicitly permits a local ext:: upload-pack shim
    # in its throwaway clone. Don't override that clone's protocol policy.
    env.update(GIT_CONFIG_NOSYSTEM="1", GIT_CONFIG_GLOBAL=os.devnull)
    subprocess.run(["git", "--version"], env=env, check=True)
    with tempfile.TemporaryDirectory(prefix="aura-rehearsal-") as tmp:
        data = str(Path(tmp) / "pg")
        subprocess.run(["initdb", "-D", data, "-U", "fixture", "--auth-local=trust",
                        "--auth-host=reject", "--no-sync"], env=env, check=True,
                       stdout=subprocess.DEVNULL)
        ctl = ["pg_ctl", "-w", "-D", data]
        subprocess.run([*ctl, "-l", str(Path(tmp) / "log"), "-o",
                        f"-c listen_addresses='' -k {shlex.quote(tmp)}", "start"], env=env, check=True)
        try:
            env["AURA_DB_TEST_URL"] = f"postgres://fixture@localhost/postgres?host={quote(tmp, safe='')}"
            test(env, "aura-db", "aura-db", "runner_slots::", "agent_slots::")
            test(env, "aura-api", "aura-api", "github::managed_runner::postgres::",
                 "github::managed_runner::agents::",
                 "github::managed_runner::automatic::",
                 "github::managed_runner::neither_listing", "github::managed_runner::repo_access",
                 "github::managed_runner::enrolled_candidate")
        finally:
            subprocess.run([*ctl, "-m", "fast", "stop"], check=True, env=env)
    env.pop("AURA_DB_TEST_URL")
    test(env, "aura-harness", "aura-exec-merge-queue", "runner_standby::",
         "lease::staged_successor", "runner_handback::")
    print("Disposable fixtures passed. No live Boxd, build or production handoff verified.")


if __name__ == "__main__":
    rehearse()
