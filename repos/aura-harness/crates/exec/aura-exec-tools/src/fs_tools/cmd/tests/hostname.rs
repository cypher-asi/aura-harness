use super::*;
use crate::CommandPolicy;
use serde_json::{json, Value};

const PROBE: &str = "hostname && git rev-parse --verify HEAD";

fn check(policy: CommandPolicy, input: &Value) -> Result<(), ToolError> {
    let (ctx, _dir) = tool_ctx(command_config(policy));
    enforce_command_policy(&parse_run_args(input, &ctx), &ctx)
}

#[test]
fn autonomous_policy_accepts_literal_hostname_probes_without_bypass() {
    for input in [
        json!({"program":"hostname"}),
        json!({"shell_script":"hostname", "allow_shell":true}),
        json!({"shell_script":PROBE, "allow_shell":true}),
    ] {
        check(CommandPolicy::for_autonomous_dev_loop(), &input).unwrap();
    }
}

#[test]
fn hostname_arguments_and_shell_variations_stay_forbidden() {
    for input in [
        json!({"program":"hostname", "args":["new-name"]}),
        json!({"program":"hostname", "args":["-F", "file"]}),
        json!({"shell_script":"hostname new-name"}),
        json!({"shell_script":"hostname -F file"}),
        json!({"shell_script":"hostname $(echo name)"}),
        json!({"shell_script":"hostname && hostname new-name"}),
        json!({"shell_script":format!("{PROBE}; hostname new-name")}),
        json!({"shell_script":"PATH=. hostname"}),
    ] {
        assert!(matches!(
            check(CommandPolicy::for_autonomous_dev_loop(), &input),
            Err(ToolError::Forbidden(_))
        ));
    }
}

#[test]
fn hostname_probes_do_not_override_explicit_restrictions() {
    let stock = CommandPolicy::for_autonomous_dev_loop();
    for policy in [
        CommandPolicy::restricted(),
        CommandPolicy {
            binary_allowlist: vec!["git".into()],
            ..stock.clone()
        },
        CommandPolicy {
            binary_allowlist: vec![],
            ..stock.clone()
        },
        CommandPolicy {
            command_allowlist: vec!["git".into()],
            ..stock.clone()
        },
        CommandPolicy {
            allowed_shell_scripts: vec!["echo ok".into()],
            ..stock.clone()
        },
    ] {
        assert!(matches!(
            check(policy, &json!({"shell_script":PROBE,"allow_shell":true})),
            Err(ToolError::Forbidden(_) | ToolError::CommandNotAllowed(_))
        ));
    }
    assert!(matches!(
        check(stock, &json!({"shell_script":PROBE,"allow_shell":false})),
        Err(ToolError::InvalidArguments(_))
    ));
}
