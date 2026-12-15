//! Simulate one attachment per restore. Keep names, never values.

use super::{BoxdError, FakeBoxd};
use crate::cloud_hubs::boxd::validate_plan_field;
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct State {
    pub(super) fresh: BTreeSet<String>,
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
