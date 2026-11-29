//! `aura cloud queue-bench`: which runner size pays off. For each size it
//! makes a fresh machine, sets it up (toolchain, a clone of the repo's
//! main), times the queue's check cold and then warm, and destroys the
//! machine whatever happened. The report is markdown, with each size's
//! price, for the user to read and pass on.
//!
//! ## Invariants
//!
//! - Every machine made is destroyed before the next size starts, a failed
//!   step included; a machine left by a crash deletes itself after
//!   [`BENCH_TTL_SECS`], and carries [`ROLE_QUEUE_BENCH`] so no sweep of
//!   agent machines touches it.
//! - What boxd did is reported as it did it: a refused size, or a machine
//!   that came up smaller than asked for, shows as such.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use aura_config::MachineSize;
use aura_core_types::PriceRates;

use super::runner_cost;
use crate::boot::{BootReporter, BootStage};
use crate::names::{LABEL_INSTALL, LABEL_ROLE};
use crate::provider::{MachineOrigin, NewMachine, VmProvider};

/// [`LABEL_ROLE`] of benchmark machines.
pub const ROLE_QUEUE_BENCH: &str = "queue-bench";
/// A benchmark machine deletes itself this long after creation.
pub const BENCH_TTL_SECS: u64 = 6 * 60 * 60;
/// Longest the setup (toolchain, clone) may take.
pub const SETUP_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Longest one check run may take.
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(90 * 60);
/// Where the benchmark clone lives on the machine.
pub const BENCH_DIR: &str = "/home/boxd/queue-bench";
/// A size within this share of the fastest warm run counts as as fast.
const AS_FAST: f64 = 1.10;

/// What to benchmark.
#[derive(Debug, Clone)]
pub struct BenchPlan {
    /// The sizes, in the order they run
    pub sizes: Vec<MachineSize>,
    /// This install's id, labelled on each machine
    pub install: String,
    /// The setup script ([`setup_script`])
    pub setup: String,
    /// The check, run in the clone
    pub check: String,
    /// The boxd secrets each machine gets (the repo's GitHub token)
    pub secrets: Vec<String>,
    /// Prices the costs are figured at
    pub rates: PriceRates,
    /// Makes this run's machine names unique
    pub nonce: String,
}

/// How one size went.
#[derive(Debug, Clone, PartialEq)]
pub enum BenchOutcome {
    /// It ran: how long each step took, and whether each check passed
    Ran {
        /// The setup
        setup: Duration,
        /// The first check, on a cold cache
        cold: Duration,
        /// The second, warm
        warm: Duration,
        /// Whether both checks passed
        passed: bool,
    },
    /// boxd wouldn't make it, and why
    Refused(String),
    /// A step failed, and how
    Failed {
        /// The step
        step: &'static str,
        /// What went wrong
        reason: String,
    },
}

/// One size's line of the report.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchRow {
    /// The size asked for
    pub size: MachineSize,
    /// vCPUs boxd gave, when it made the machine
    pub given_vcpu: Option<u32>,
    /// How it went
    pub outcome: BenchOutcome,
    /// Why the machine couldn't be destroyed, if it couldn't
    pub destroy_error: Option<String>,
}

/// The whole benchmark.
#[derive(Debug, Clone, PartialEq)]
pub struct BenchReport {
    /// One row per size, in the order they ran
    pub rows: Vec<BenchRow>,
    /// Prices the costs are figured at
    pub rates: PriceRates,
}

/// The setup a benchmark machine runs: rustup's stable toolchain,
/// cargo-nextest, and a shallow clone of `clone_url`'s default branch in
/// [`BENCH_DIR`]. With `token_env`, the variable holding the repository
/// secret's placeholder (boxd swaps it for the token on the way to
/// GitHub), git sends it as its password, as agent machines do.
#[must_use]
pub fn setup_script(clone_url: &str, token_env: Option<&str>) -> String {
    let credentials = token_env.map_or_else(String::new, |env| {
        format!(
            "printf 'https://x-access-token:%s@github.com\\n' \"${env}\" > \"$HOME/.git-credentials\"; \
             chmod 600 \"$HOME/.git-credentials\"; git config --global credential.helper store; "
        )
    });
    format!(
        "set -e; {credentials}command -v cargo >/dev/null 2>&1 || \
         (curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal); \
         . \"$HOME/.cargo/env\"; \
         cargo nextest --version >/dev/null 2>&1 || cargo install --locked cargo-nextest; \
         rm -rf {BENCH_DIR}; git clone --depth 50 '{clone_url}' {BENCH_DIR}"
    )
}

/// The check a benchmark machine runs, in its clone: the queue's own,
/// with every project checked (no `AURA_QUEUE_BASE`).
#[must_use]
pub fn check_script() -> String {
    format!(
        ". \"$HOME/.cargo/env\"; cd {BENCH_DIR}; unset AURA_QUEUE_BASE; \
         bash scripts/queue-check.sh test"
    )
}

/// Run `plan`, one size at a time.
pub async fn run_bench(provider: &dyn VmProvider, plan: &BenchPlan) -> BenchReport {
    let mut rows = Vec::with_capacity(plan.sizes.len());
    for size in &plan.sizes {
        tracing::info!(%size, "Benchmarking the merge queue's check");
        rows.push(bench_size(provider, plan, *size).await);
    }
    BenchReport {
        rows,
        rates: plan.rates.clone(),
    }
}

async fn bench_size(provider: &dyn VmProvider, plan: &BenchPlan, size: MachineSize) -> BenchRow {
    let spec = bench_machine(plan, size);
    let created = match provider.create(&spec, &MachineOrigin::Fresh).await {
        Ok(created) => created,
        Err(error) => {
            return BenchRow {
                size,
                given_vcpu: None,
                outcome: BenchOutcome::Refused(error.to_string()),
                destroy_error: None,
            }
        }
    };
    let outcome = run_steps(provider, plan, &created.name).await;
    let destroy_error = provider
        .destroy(&created.name)
        .await
        .err()
        .map(|error| error.to_string());
    BenchRow {
        size,
        given_vcpu: Some(created.vcpu),
        outcome,
        destroy_error,
    }
}

fn bench_machine(plan: &BenchPlan, size: MachineSize) -> NewMachine {
    let mut machine = NewMachine::named(format!(
        "aura-qbench-{}-{}",
        size.as_spec(),
        crate::names::dns_fragment(&plan.nonce)
    ));
    machine.size = size;
    machine.labels = BTreeMap::from([
        (LABEL_INSTALL.to_string(), plan.install.clone()),
        (LABEL_ROLE.to_string(), ROLE_QUEUE_BENCH.to_string()),
    ]);
    machine.delete_after_secs = Some(BENCH_TTL_SECS);
    machine.secrets.clone_from(&plan.secrets);
    machine
}

async fn run_steps(provider: &dyn VmProvider, plan: &BenchPlan, machine: &str) -> BenchOutcome {
    let failed = |step, reason: String| BenchOutcome::Failed { step, reason };
    let boot = BootReporter::none();
    if let Err(error) =
        crate::machine_up::await_up(provider, machine, BootStage::Create, &boot).await
    {
        return failed("come up", error.to_string());
    }
    let (setup, ok) = match timed(provider, machine, &plan.setup, SETUP_TIMEOUT).await {
        Ok(run) => run,
        Err(reason) => return failed("setup", reason),
    };
    if !ok.0 {
        return failed("setup", ok.1);
    }
    let (cold, (cold_ok, _)) = match timed(provider, machine, &plan.check, CHECK_TIMEOUT).await {
        Ok(run) => run,
        Err(reason) => return failed("cold check", reason),
    };
    let (warm, (warm_ok, _)) = match timed(provider, machine, &plan.check, CHECK_TIMEOUT).await {
        Ok(run) => run,
        Err(reason) => return failed("warm check", reason),
    };
    BenchOutcome::Ran {
        setup,
        cold,
        warm,
        passed: cold_ok && warm_ok,
    }
}

/// Run `command` on `machine`: how long it took, whether it exited 0,
/// and the end of its error output.
async fn timed(
    provider: &dyn VmProvider,
    machine: &str,
    command: &str,
    timeout: Duration,
) -> Result<(Duration, (bool, String)), String> {
    let started = Instant::now();
    let output = provider
        .exec(machine, command, None, timeout)
        .await
        .map_err(|error| error.to_string())?;
    let stderr = String::from_utf8_lossy(&output.stderr);
    let tail: String = stderr.lines().rev().take(5).collect::<Vec<_>>().join(" / ");
    Ok((started.elapsed(), (output.exit_code == 0, tail)))
}

impl BenchReport {
    /// The size to pick: the smallest whose warm check passed within 10%
    /// of the fastest one.
    #[must_use]
    pub fn pick(&self) -> Option<MachineSize> {
        let warm: Vec<(MachineSize, Duration)> = self
            .rows
            .iter()
            .filter_map(|row| match row.outcome {
                BenchOutcome::Ran {
                    warm, passed: true, ..
                } => Some((row.size, warm)),
                _ => None,
            })
            .collect();
        let fastest = warm.iter().map(|(_, took)| *took).min()?;
        // Within the share, or within a second: runs that differ by less
        // are noise, and the smaller size is as good.
        let limit = (fastest.as_secs_f64() * AS_FAST).max(fastest.as_secs_f64() + 1.0);
        warm.iter()
            .filter(|(_, took)| took.as_secs_f64() <= limit)
            .map(|(size, _)| *size)
            .min()
    }

    /// The report as markdown.
    #[must_use]
    pub fn markdown(&self) -> String {
        let currency = &self.rates.currency;
        let mut out = format!(
            "# Merge queue runner benchmark\n\n\
             `bash scripts/queue-check.sh test` on a fresh machine of each size, \
             cold and then warm. Costs at boxd's rates, in {currency}.\n\n\
             | size | vCPU | GiB | setup | cold | warm | {currency}/h testing | {currency}/month idle awake | result |\n\
             |---|---|---|---|---|---|---|---|---|\n"
        );
        for row in &self.rows {
            out.push_str(&self.row_line(row));
        }
        match self.pick() {
            Some(size) => out.push_str(&format!(
                "\nPick: **{size}**, the smallest within 10% of the fastest warm check. \
                 Set `AURA_QUEUE_RUNNER_SIZE={size}`, or leave it unset for the largest allowed.\n"
            )),
            None => out.push_str("\nNo size passed both checks; nothing to pick.\n"),
        }
        out
    }

    fn row_line(&self, row: &BenchRow) -> String {
        let cost = runner_cost(row.size, &self.rates);
        let (setup, cold, warm, mut result) = match &row.outcome {
            BenchOutcome::Ran {
                setup,
                cold,
                warm,
                passed,
            } => (
                minutes(*setup),
                minutes(*cold),
                minutes(*warm),
                if *passed {
                    "passed".to_string()
                } else {
                    "a check failed".to_string()
                },
            ),
            BenchOutcome::Refused(why) => dashes(format!("refused by boxd: {why}")),
            BenchOutcome::Failed { step, reason } => dashes(format!("{step} failed: {reason}")),
        };
        if let Some(given) = row.given_vcpu.filter(|given| *given != row.size.vcpu()) {
            result.push_str(&format!("; boxd gave {given} vCPU instead"));
        }
        if let Some(error) = &row.destroy_error {
            result.push_str(&format!(
                "; NOT destroyed ({error}): it deletes itself in 6 h"
            ));
        }
        format!(
            "| {} | {} | {} | {setup} | {cold} | {warm} | {:.2} | {:.0} | {} |\n",
            row.size,
            row.size.vcpu(),
            row.size.memory_gib(),
            cost.busy,
            cost.idle_month,
            result.replace('|', "/"),
        )
    }
}

fn dashes(result: String) -> (String, String, String, String) {
    ("-".into(), "-".into(), "-".into(), result)
}

fn minutes(took: Duration) -> String {
    format!("{:.1} min", took.as_secs_f64() / 60.0)
}

mod boxd;
#[cfg(test)]
mod tests;

pub use boxd::{bench_on_boxd, plan_for, BenchRequest};
