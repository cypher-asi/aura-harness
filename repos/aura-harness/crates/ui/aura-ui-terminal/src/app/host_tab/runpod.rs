//! Session placement from the same member-scoped tool stream for local and
//! remote agents. Neither chat focus nor account inventory implies ownership.

use super::App;
use crate::events::UiCommand;
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Default)]
pub(super) struct RunPod {
    calls: HashMap<String, HashMap<String, String>>,
    pods: HashMap<String, Pod>,
}

#[derive(Debug)]
struct Pod {
    member: String,
    gpu: Option<String>,
}

impl App {
    /// Observe before swapping in an offscreen chat: the active id may
    /// belong to someone else and the view itself can be evicted.
    pub(in crate::app) fn observe_runpod(&mut self, member: &str, command: &UiCommand) {
        let pending = &mut self.host.cloud.runpod.calls;
        match command {
            UiCommand::ShowTool(tool) if tool.name.starts_with("runpod_") => {
                pending
                    .entry(member.to_owned())
                    .or_default()
                    .insert(tool.id.clone(), tool.name.clone());
            }
            UiCommand::CompleteTool {
                id,
                result,
                success,
            } => {
                let Some(name) = pending.get_mut(member).and_then(|calls| calls.remove(id)) else {
                    return;
                };
                if *success {
                    self.record_runpod(member, &name, result);
                }
            }
            UiCommand::Complete => {
                pending.remove(member);
            }
            _ => {}
        }
    }

    pub(crate) fn record_runpod(&mut self, member: &str, name: &str, result: &str) {
        let Ok(value) = serde_json::from_str::<Value>(result) else {
            return;
        };
        let state = &mut self.host.cloud.runpod;
        match name {
            "runpod_create_pod" => state.update(&value["pod"], Some(member)),
            "runpod_pod_action" => match value["action"].as_str() {
                Some("start" | "restart") => state.update(&value["pod"], Some(member)),
                Some("stop") => state.release(&value["pod"]["id"]),
                _ => return,
            },
            "runpod_terminate_pod" => state.release(&value["terminated"]),
            "runpod_get_pod" => state.update(&value, None),
            "runpod_list_pods" => {
                // Lists may be paginated. Absence isn't a release.
                if let Some(rows) = value["pods"].as_array() {
                    for row in rows {
                        state.update(row, None);
                    }
                }
            }
            _ => return,
        }
        self.ticks.redraw = true;
    }

    pub(crate) fn runpod_label(&self, member: &str) -> Option<String> {
        let mut owned = self
            .host
            .cloud
            .runpod
            .pods
            .values()
            .filter(|pod| pod.member == member)
            .peekable();
        owned.peek()?;
        let mut gpus = owned
            .filter_map(|pod| pod.gpu.as_deref())
            .collect::<Vec<_>>();
        gpus.sort_unstable();
        gpus.dedup();
        Some(if gpus.is_empty() {
            "RunPod".into()
        } else {
            format!("RunPod · {}", gpus.join(", "))
        })
    }
}

impl RunPod {
    fn release(&mut self, id: &Value) {
        if let Some(id) = id.as_str() {
            self.pods.remove(id);
        }
    }

    fn update(&mut self, row: &Value, claim: Option<&str>) {
        let Some(id) = row["id"].as_str().filter(|id| !id.trim().is_empty()) else {
            return;
        };
        if matches!(
            row["status"].as_str(),
            Some(
                "STOPPED"
                    | "STOPPING"
                    | "EXITED"
                    | "TERMINATED"
                    | "TERMINATING"
                    | "FAILED"
                    | "DELETED"
            )
        ) {
            self.pods.remove(id);
            return;
        }
        let pod = if let Some(member) = claim {
            let pod = self.pods.entry(id.to_owned()).or_insert_with(|| Pod {
                member: String::new(),
                gpu: None,
            });
            member.clone_into(&mut pod.member);
            pod
        } else if let Some(pod) = self.pods.get_mut(id) {
            pod
        } else {
            return;
        };
        if let Some(gpu) = row["gpu"]
            .as_str()
            .map(str::trim)
            .filter(|gpu| !gpu.is_empty())
        {
            pod.gpu = Some(gpu.to_owned());
        }
    }
}

#[cfg(test)]
mod tests;
