//! NODE's settings edited from the panel: a click on an agent's
//! definition, prompt, model or timeout, or on a schedule's cron, asks
//! for the new value on the input line, filled with the one it has; Enter
//! sets it and Esc leaves it. A click on an agent's placement flips it
//! between the cloud and this machine. Each change is an edit of the
//! canvas ([`crate::canvas::Edit::SetNode`]), saved to the core as every
//! other edit is, and refused there when the workflow would not be valid.

use super::App;
use crate::canvas::{AgentStep, Node, NodeKind, Placement, Trigger};

/// A setting of a node that the panel edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeField {
    /// The permanent agent an agent node is an instance of
    Agent,
    /// What the agent is asked to do
    Prompt,
    /// The model it runs on; empty for the default
    Model,
    /// How long it may run, in seconds
    Timeout,
    /// In the cloud or on this machine
    Placement,
    /// A schedule ignition's cron
    Schedule,
}

impl NodeField {
    /// How the panel labels it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Agent => "Agent",
            Self::Prompt => "Prompt",
            Self::Model => "Model",
            Self::Timeout => "Timeout",
            Self::Placement => "Placement",
            Self::Schedule => "Schedule",
        }
    }

    /// The fields of `node` the panel edits, in the order it shows them.
    #[must_use]
    pub const fn of(node: &Node) -> &'static [Self] {
        match &node.kind {
            NodeKind::Agent(_) => &[
                Self::Agent,
                Self::Prompt,
                Self::Placement,
                Self::Model,
                Self::Timeout,
            ],
            NodeKind::Ignition(Trigger::Schedule { .. }) => &[Self::Schedule],
            NodeKind::Ignition(_) => &[],
        }
    }

    /// What it is set to on `node`, as the input line is filled with it.
    #[must_use]
    pub fn value(self, node: &Node) -> String {
        match (&node.kind, self) {
            (NodeKind::Agent(step), Self::Agent) => step.definition.clone(),
            (NodeKind::Agent(step), Self::Prompt) => step.prompt.clone(),
            (NodeKind::Agent(step), Self::Model) => step.model.clone().unwrap_or_default(),
            (NodeKind::Agent(step), Self::Timeout) => {
                step.timeout_s.map(|s| s.to_string()).unwrap_or_default()
            }
            (NodeKind::Agent(step), Self::Placement) => match step.placement {
                Placement::Cloud => "cloud".to_string(),
                Placement::Local => "local".to_string(),
            },
            (NodeKind::Ignition(Trigger::Schedule { cron }), Self::Schedule) => cron.clone(),
            _ => String::new(),
        }
    }
}

impl App {
    /// Edit `field` of the node selected on the canvas: flip its
    /// placement, or ask for the new value on the input line.
    pub(super) fn edit_node_field(&mut self, field: NodeField) {
        let Some(node) = self
            .workflow
            .as_ref()
            .and_then(|workflow| workflow.editor.selected_node())
        else {
            return;
        };
        let id = node.id.clone();
        if field == NodeField::Placement {
            let flipped = match NodeField::Placement.value(node).as_str() {
                "cloud" => "local",
                _ => "cloud",
            };
            self.set_node_field(&id, field, flipped);
            return;
        }
        let value = field.value(node);
        let title = crate::canvas::term::title(node);
        self.ask_node_setting(id, field, (&title, value));
    }

    /// Set `field` of node `id` to `answer`, as the input line answered,
    /// and save; say why when it can't be.
    pub(crate) fn set_node_field(&mut self, id: &str, field: NodeField, answer: &str) {
        let Some(workflow) = self.workflow.as_mut() else {
            return;
        };
        let Some(node) = workflow.editor.graph().node(id) else {
            return;
        };
        let set = with_field(&node.kind, field, answer.trim());
        match set {
            Ok(kind) => {
                if workflow.editor.set_node(id, kind).is_err() {
                    workflow.notice = Some(format!("{} not changed", field.label()));
                }
                self.save_workflow_edits();
            }
            Err(why) => workflow.notice = Some(why.to_string()),
        }
        self.ticks.redraw = true;
    }
}

/// `kind` with `field` set to `answer`, or why it can't be.
fn with_field(kind: &NodeKind, field: NodeField, answer: &str) -> Result<NodeKind, &'static str> {
    match kind {
        NodeKind::Agent(step) => agent_with(step, field, answer).map(NodeKind::Agent),
        NodeKind::Ignition(Trigger::Schedule { .. }) if field == NodeField::Schedule => {
            if answer.is_empty() {
                return Err("A schedule needs its cron, as 0 9 * * *");
            }
            Ok(NodeKind::Ignition(Trigger::Schedule {
                cron: answer.to_string(),
            }))
        }
        NodeKind::Ignition(_) => Err("This ignition has nothing to set here"),
    }
}

/// `step` with `field` set to `answer`, or why it can't be.
fn agent_with(step: &AgentStep, field: NodeField, answer: &str) -> Result<AgentStep, &'static str> {
    let mut step = step.clone();
    match field {
        NodeField::Agent if answer.is_empty() => return Err("A node needs its agent"),
        NodeField::Agent => step.definition = answer.to_string(),
        NodeField::Prompt => step.prompt = answer.to_string(),
        NodeField::Model => {
            let default = answer.is_empty() || answer.eq_ignore_ascii_case("default");
            step.model = (!default).then(|| answer.to_string());
        }
        NodeField::Timeout => step.timeout_s = Some(seconds(answer)?),
        NodeField::Placement => {
            step.placement = if answer.eq_ignore_ascii_case("local") {
                Placement::Local
            } else {
                Placement::Cloud
            };
        }
        NodeField::Schedule => return Err("An agent has no schedule"),
    }
    Ok(step)
}

/// `90`, `90s`, `5m` or `1h` in seconds, more than none.
fn seconds(answer: &str) -> Result<u32, &'static str> {
    const WHY: &str = "A timeout is a number of seconds, as 90, 5m or 1h";
    let (number, unit) = match answer.char_indices().last() {
        Some((at, 's')) => (&answer[..at], 1),
        Some((at, 'm')) => (&answer[..at], 60),
        Some((at, 'h')) => (&answer[..at], 3600),
        _ => (answer, 1),
    };
    let number: u32 = number.trim().parse().map_err(|_| WHY)?;
    number.checked_mul(unit).filter(|&s| s > 0).ok_or(WHY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_timeout_reads_seconds_minutes_and_hours() {
        for (answer, want) in [
            ("90", Ok(90)),
            ("90s", Ok(90)),
            ("5m", Ok(300)),
            ("1h", Ok(3600)),
        ] {
            assert_eq!(seconds(answer), want, "{answer}");
        }
        for answer in ["", "0", "soon", "-5", "5d"] {
            assert!(seconds(answer).is_err(), "{answer}");
        }
    }

    #[test]
    fn a_model_of_default_or_nothing_is_the_default() {
        let step = AgentStep {
            model: Some("opus".to_string()),
            ..AgentStep::default()
        };
        for answer in ["", "default", "Default"] {
            let set = agent_with(&step, NodeField::Model, answer).unwrap();
            assert_eq!(set.model, None, "{answer}");
        }
        let set = agent_with(&step, NodeField::Model, "sonnet").unwrap();
        assert_eq!(set.model.as_deref(), Some("sonnet"));
    }

    #[test]
    fn an_agent_and_a_schedule_cannot_be_emptied() {
        let step = NodeKind::Agent(AgentStep::default());
        assert!(with_field(&step, NodeField::Agent, "").is_err());
        let schedule = NodeKind::Ignition(Trigger::Schedule {
            cron: "0 9 * * *".to_string(),
        });
        assert!(with_field(&schedule, NodeField::Schedule, "").is_err());
        let set = with_field(&schedule, NodeField::Schedule, "*/5 * * * *");
        let cron = Trigger::Schedule {
            cron: "*/5 * * * *".to_string(),
        };
        assert_eq!(set, Ok(NodeKind::Ignition(cron)));
        assert!(with_field(
            &NodeKind::Ignition(Trigger::Manual),
            NodeField::Schedule,
            "x"
        )
        .is_err());
    }
}
