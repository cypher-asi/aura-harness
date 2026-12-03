//! Render Network's settings: the spending limits, the estimate's
//! inputs and the transfer size limits, as the panel shows them.

use crate::manifest::{ConfigField, FieldKind};
use aura_exec_tools::render_network::transfer::TransferLimits;
use aura_exec_tools::render_network::SpendLimits;

/// The number fields: key, label and whether it is whole.
const NUMBER_FIELDS: [(&str, &str, bool); 8] = [
    (
        "max_credits_per_job",
        "Most one job may cost (credits, 1 = 1 EUR)",
        false,
    ),
    (
        "max_credits_per_month",
        "Most jobs may cost in a month (credits)",
        false,
    ),
    ("max_frames_per_job", "Most frames in one job", true),
    ("max_gpus", "Most GPUs per node", true),
    (
        "max_vram_gb",
        "Highest minimum VRAM a job may ask for (GB)",
        true,
    ),
    ("ob_score", "Your OctaneBench score, for estimates", false),
    (
        "economy_credits_per_obh",
        "Economy rate (credits per OctaneBench-hour)",
        false,
    ),
    (
        "priority_credits_per_obh",
        "Priority rate (credits per OctaneBench-hour)",
        false,
    ),
];

/// Config field `key`'s default under `limits`; the estimate's inputs
/// have none, since Render publishes no rates.
fn default_of(key: &str, limits: &SpendLimits) -> Option<String> {
    match key {
        "max_credits_per_job" => Some(format!("{:.2}", limits.max_credits_per_job)),
        "max_credits_per_month" => Some(format!("{:.2}", limits.max_credits_per_month)),
        "max_frames_per_job" => Some(limits.max_frames.to_string()),
        "max_gpus" => Some(limits.max_gpus.to_string()),
        "max_vram_gb" => Some(limits.max_vram_gb.to_string()),
        "allowed_tiers" => Some("economy".to_string()),
        "auto_approve" => Some(limits.allow_auto_approve.to_string()),
        _ => None,
    }
}

pub(super) fn config_fields() -> Vec<ConfigField> {
    let limits = SpendLimits::default();
    let field = |key: &str, label: &str, kind: FieldKind| {
        let mut field = ConfigField::new(key, label, kind);
        field.default = default_of(key, &limits);
        field
    };
    let mut fields: Vec<ConfigField> = NUMBER_FIELDS
        .into_iter()
        .map(|(key, label, integer)| {
            let kind = FieldKind::Number {
                min: Some(0.0),
                max: None,
                integer,
            };
            field(key, label, kind)
        })
        .collect();
    let tiers = ["economy", "priority", "economy,priority"].map(str::to_string);
    let tiers = field(
        "allowed_tiers",
        "Tiers jobs may use",
        FieldKind::Choice(tiers.to_vec()),
    );
    fields.insert(3, tiers);
    let approve = "Let jobs approve frames without review";
    fields.insert(6, field("auto_approve", approve, FieldKind::Bool));
    fields.extend(transfer_fields());
    fields
}

/// The transfer size limits, in GB.
fn transfer_fields() -> impl Iterator<Item = ConfigField> {
    TransferLimits::FIELDS.into_iter().map(|(key, label)| {
        let max = (key == "max_upload_gb").then_some(100.0);
        let kind = FieldKind::Number {
            min: Some(0.0),
            max,
            integer: false,
        };
        let mut field = ConfigField::new(key, label, kind);
        field.default = TransferLimits::default_of(key);
        field
    })
}
