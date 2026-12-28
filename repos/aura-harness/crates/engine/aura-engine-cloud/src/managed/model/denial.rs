//! Model refusals can come from a proxy. Interpret only fixed protocol
//! values and keep all displayed guidance local, including on older APIs.

use serde_json::Value;

pub(super) fn advice(error: &Value) -> &'static str {
    error["model_reason"]
        .as_str()
        .and_then(reason)
        .or_else(|| legacy(error["message"].as_str()?))
        .unwrap_or("Aura could not authorize this model on the VM. Check the selection in /model.")
}

fn reason(code: &str) -> Option<&'static str> {
    Some(match code {
        "allocation" => "Aura could not verify that this VM belongs to the agent. Refresh the cloud connection.",
        "not_running" => "The VM is not running. Wake it before sending another message.",
        "plan" => "Aura could not verify or renew the selected plan. Check the linked account in /login.",
        "node_unsupported" => "This VM runs an older Aura node. It needs an update to select a model.",
        "gateway" => "Aura could not issue a Gateway grant. Try again later.",
        "revision_changed" => "The VM’s model selection changed. Refresh and check /model before retrying.",
        "node_probe" => "Aura could not check the node’s model support. Check that the node is running.",
        "plan_switch" => "Aura could not switch the VM’s plan. Check the current selection in /model.",
        "node_update" => "The node did not confirm the model change. Check the VM before retrying.",
        "grant_activation" => "Aura could not activate the selected plan on the VM. Check the linked account in /login.",
        "confirmation" => "Aura could not confirm the VM’s model settings. Refresh before retrying.",
        _ => return None,
    })
}

fn legacy(message: &str) -> Option<&'static str> {
    reason(match message {
        "Could not verify this member’s VM allocation." => "allocation",
        "The member’s VM is not running." => "not_running",
        "Could not verify or renew the selected plan for this VM." => "plan",
        "The node on this VM is too old to select a model. Start this member on a new VM." => {
            "node_unsupported"
        }
        "Could not issue a Gateway grant. Try again later." => "gateway",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn display(error: &Value) -> String {
        super::super::refusal("model", "VM_MODEL_DENIED", error).to_string()
    }

    #[test]
    fn model_denial_recognizes_only_the_exact_legacy_messages() {
        for (message, code) in [
            (
                "Could not verify this member’s VM allocation.",
                "allocation",
            ),
            ("The member’s VM is not running.", "not_running"),
            (
                "Could not verify or renew the selected plan for this VM.",
                "plan",
            ),
            (
                "The node on this VM is too old to select a model. Start this member on a new VM.",
                "node_unsupported",
            ),
            (
                "Could not issue a Gateway grant. Try again later.",
                "gateway",
            ),
        ] {
            let expected = reason(code).unwrap();
            assert_eq!(advice(&json!({"message": message})), expected);
            assert_eq!(
                advice(&json!({"message": message, "model_reason": "unknown"})),
                expected
            );
            let altered = json!({"message": format!("{message} PRIVATE")});
            assert_eq!(advice(&altered), advice(&json!({})));
            assert!(!display(&altered).contains("PRIVATE"));
        }
    }

    #[test]
    fn model_denial_prefers_known_codes_and_retains_only_safe_references() {
        const ID: &str = "0123456789abcdef0123456789abcdef";
        for code in [
            "allocation",
            "not_running",
            "plan",
            "node_unsupported",
            "gateway",
            "revision_changed",
            "node_probe",
            "plan_switch",
            "node_update",
            "grant_activation",
            "confirmation",
        ] {
            let response = json!({
                "model_reason": code, "message": "The member’s VM is not running.",
                "launch_code": "MODEL_ACCESS", "request_id": ID, "details": "PRIVATE"
            });
            let shown = display(&response);
            assert!(shown.contains(reason(code).unwrap()), "{shown}");
            assert!(shown.contains("VM_MODEL_DENIED / MODEL_ACCESS"));
            assert!(shown.contains(ID));
            assert!(!shown.contains("PRIVATE"));
            assert!(!shown.contains(".."));
        }
    }

    #[test]
    fn model_denial_never_displays_unknown_or_unbounded_response_fields() {
        let response = json!({
            "model_reason": "plan_switch PRIVATE", "message": "PRIVATE".repeat(4_000),
            "launch_code": "MODEL_ACCESS PRIVATE", "request_id": "PRIVATE"
        });
        assert_eq!(display(&response), display(&json!({})));
        assert!(display(&response).len() < 240);
    }
}
