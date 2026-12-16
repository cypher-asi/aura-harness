//! Explicit task record migration; the general migration remains a no-op.

use crate::cli::MigrateArgs;

pub(super) fn cmd_migrate(args: &MigrateArgs) -> anyhow::Result<()> {
    if let Some(crate::cli::MigrateSubcommand::Task {
        workspace,
        id,
        apply,
    }) = &args.action
    {
        anyhow::ensure!(
            !(args.dry_run && *apply),
            "--dry-run conflicts with --apply"
        );
        let report = aura_app::task_repair::migrate_task(workspace, id, *apply)?;
        println!(
            "{}: {} {}; archive {}; active record {}",
            if *apply { "applied" } else { "offline preview" },
            if report.tracked {
                "restore tracked"
            } else {
                "remove untracked"
            },
            report.legacy.display(),
            report.archive.display(),
            report.active.display()
        );
    } else {
        cmd_migrate_stub(args);
    }
    Ok(())
}

/// `aura migrate` (Phase 4a stub).
///
/// Intentionally a no-op today. Future phases will populate this
/// with the Codex → Aura state migration (config, credentials,
/// session history). Documented in the plan
/// (`phase-4a-config-aura-home`) so the CLI surface is stable when
/// later phases land the real migration logic.
fn cmd_migrate_stub(args: &MigrateArgs) {
    eprintln!(
        "aura migrate stub - Phase 4a placeholder; no migration actions performed (dry_run={})",
        args.dry_run
    );
}
