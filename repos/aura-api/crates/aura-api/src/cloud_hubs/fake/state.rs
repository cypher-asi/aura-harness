use super::*;

impl FakeState {
    pub(super) fn insert(&mut self, vm: Vm) -> String {
        self.next_id += 1;
        let id = format!("fake:{}", self.next_id);
        self.instance_ids.insert(vm.name.clone(), id.clone());
        self.runner_specs.remove(&vm.name);
        self.machines.insert(vm.name.clone(), vm);
        id
    }

    pub(super) fn resolve<'a>(&'a self, target: &'a str) -> &'a str {
        self.instance_ids
            .iter()
            .find_map(|(name, id)| (id == target).then_some(name.as_str()))
            .unwrap_or(target)
    }

    pub(super) fn create(&mut self, vm: &NewHubVm) -> Result<(Vm, String), BoxdError> {
        if self.machines.contains_key(&vm.name) {
            return Err(BoxdError::AlreadyExists { op: "CreateVm" });
        }
        let made = Vm {
            name: vm.name.clone(),
            status: self.boots.clone().unwrap_or(VmStatus::Running),
            isolated: true,
            shared: false,
            labels: vm.labels.clone(),
            region: "nyc".to_string(),
            domain: format!("{}.boxd.sh", vm.name),
        };
        let id = self.insert(made.clone());
        Ok((made, id))
    }
}
