//! What each tab of the agents panel lists, for the wheel test.

use super::*;

/// Fill what the agents panel's `tab` lists and show it.
pub(super) fn fill_agents(app: &mut App, tab: AgentsTab) -> List {
    list_rows(app, tab);
    app.show_agents_tab(tab);
    app.focus = PanelFocus::Swarm;
    let highlight: fn(&App) -> Option<usize> = match tab {
        AgentsTab::Channels => |app| Some(app.selected_channel()),
        AgentsTab::Projects => |app| Some(app.selected_agent()),
        AgentsTab::Roster => |app| Some(app.definitions.selected),
        AgentsTab::Bench => |app| Some(app.selected_bench()),
        AgentsTab::Archive => |app| Some(app.archived.selected),
        AgentsTab::Integrations => |app| Some(app.selected_integration()),
        AgentsTab::Workflows => |app| Some(app.selected_workflow()),
    };
    List {
        name: format!("{tab:?}"),
        area: |app| app.areas.swarm,
        highlight,
    }
}

/// Send `app` the rows `tab` lists.
fn list_rows(app: &mut App, tab: AgentsTab) {
    match tab {
        AgentsTab::Channels | AgentsTab::Projects => {}
        AgentsTab::Roster => {
            let definitions = (0..ROWS)
                .map(|n| AgentDefinitionSummary {
                    name: format!("def{n:02}"),
                    ..AgentDefinitionSummary::default()
                })
                .collect();
            app.process_command(UiCommand::SetAgentDefinitions(definitions));
        }
        AgentsTab::Bench => {
            let benches = (0..ROWS)
                .map(|n| crate::events::BenchView {
                    id: format!("{n}"),
                    root: "aa".to_string(),
                    name: format!("Compare {n:02}"),
                    title: format!("work {n:02}"),
                    ..crate::events::BenchView::default()
                })
                .collect();
            app.process_command(UiCommand::BenchList { benches });
        }
        AgentsTab::Archive => {
            let archived = (0..ROWS)
                .map(|n| crate::events::AgentSummary {
                    last_active_ms: Some(1_700_000_000_000),
                    ..agent(&format!("z{n:02}"), &format!("Old {n:02}"))
                })
                .collect();
            app.process_command(UiCommand::SetArchivedAgents(archived));
        }
        AgentsTab::Integrations | AgentsTab::Workflows => service_rows(app, tab),
    }
}

/// Send `app` the integrations or workflows `tab` lists.
fn service_rows(app: &mut App, tab: AgentsTab) {
    match tab {
        AgentsTab::Integrations => {
            let integrations = (0..ROWS)
                .map(|n| crate::events::IntegrationView {
                    id: format!("svc{n}"),
                    name: format!("Service {n:02}"),
                    ..crate::events::IntegrationView::default()
                })
                .collect();
            app.process_command(UiCommand::SetIntegrations(integrations));
        }
        AgentsTab::Workflows => {
            let workflows = (0..ROWS)
                .map(|n| crate::events::WorkflowView {
                    id: format!("wf{n}"),
                    name: format!("Workflow {n:02}"),
                    ..crate::events::WorkflowView::default()
                })
                .collect();
            app.process_command(UiCommand::SetWorkflows(workflows));
        }
        _ => {}
    }
}
