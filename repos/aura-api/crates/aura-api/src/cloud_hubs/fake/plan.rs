//! Simulate a fresh attachment and subsequent claimed plan switches. Names only.

use super::{BoxdError, FakeBoxd};
use crate::cloud_hubs::boxd::{validate_plan_field, validate_plan_switch};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct State {
    pub(super) fresh: BTreeSet<String>,
    pub(super) pending: BTreeSet<String>,
    pub(super) attached: BTreeMap<String, String>,
    names: BTreeSet<String>,
}

impl FakeBoxd {
    pub(super) fn write_plan(&self, name: &str, value: &str) -> Result<(), BoxdError> {
        validate_plan_field("SetVar", name)?;
        validate_plan_field("SetVar", value)?;
        self.call("SetPlanSecret", name)
            .map_err(BoxdError::redact_secret)?;
        self.state().plan.names.insert(name.into());
        Ok(())
    }

    pub(super) fn attach_plan(&self, id: &str, name: &str) -> Result<(), BoxdError> {
        const OP: &str = "AttachPlanSecret";
        validate_plan_field(OP, name)?;
        self.call(OP, &format!("{id} {name}"))
            .map_err(BoxdError::redact_secret)?;
        let mut state = self.state();
        if !state.plan.fresh.remove(id) || !state.plan.names.contains(name) {
            return Err(BoxdError::NotFound { op: OP });
        }
        let vm = state
            .instance_ids
            .iter()
            .find_map(|(key, current)| (current == id).then_some(key))
            .and_then(|key| state.machines.get(key))
            .ok_or(BoxdError::NotFound { op: OP })?;
        if !vm.isolated || vm.shared || !Self::reaches(&state, vm) {
            return Err(BoxdError::PermissionDenied { op: OP });
        }
        state.plan.attached.insert(id.into(), name.into());
        Ok(())
    }

    pub(super) fn replace_plan(
        &self,
        id: &str,
        expected: &BTreeMap<String, String>,
        labels: &BTreeMap<String, String>,
        old: Option<&str>,
        new: Option<&str>,
    ) -> Result<(), BoxdError> {
        const OP: &str = "SwitchPlan";
        validate_plan_switch(id, expected, labels, old, new)?;
        self.call(OP, id).map_err(BoxdError::redact_secret)?;
        let mut state = self.state();
        let name = state.resolve(id).to_owned();
        if state.instance_ids.get(&name).map(String::as_str) != Some(id)
            || new.is_some_and(|secret| !state.plan.names.contains(secret))
        {
            return Err(BoxdError::NotFound { op: OP });
        }
        if name == id
            || state.foreign.contains(&name)
            || state.runner_specs.contains_key(&name)
            || state.plan.pending.contains(id)
            || state.plan.attached.get(id).map(String::as_str) != old
        {
            return Err(BoxdError::PermissionDenied { op: OP });
        }
        let vm = state
            .machines
            .get_mut(&name)
            .ok_or(BoxdError::NotFound { op: OP })?;
        if vm.name != name || !vm.isolated || vm.shared || &vm.labels != expected {
            return Err(BoxdError::PermissionDenied { op: OP });
        }
        vm.labels.clone_from(labels);
        if let Some(secret) = new {
            state.plan.attached.insert(id.into(), secret.into());
        } else {
            state.plan.attached.remove(id);
        }
        Ok(())
    }

    pub(super) fn remove_plan(&self, name: &str) -> Result<(), BoxdError> {
        validate_plan_field("RemoveVar", name)?;
        match self.call("RemovePlanSecret", name) {
            Ok(()) | Err(BoxdError::NotFound { .. }) => {
                self.state().plan.names.remove(name);
                Ok(())
            }
            Err(err) => Err(err.redact_secret()),
        }
    }
}
