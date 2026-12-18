//! Inventory and lifecycle resolve names against the tenant’s recorded slots.
use super::*;
use aura_db::{Tenant, VmSlot};

impl Account {
    fn numbered(&self, n: i16) -> String {
        if n == 0 {
            self.name.clone()
        } else {
            format!("{}-{n}", self.name)
        }
    }

    fn bind(mut self, row: VmSlot) -> Result<Self, Error> {
        if row.machine != self.numbered(row.ordinal)
            && !(row.ordinal == 0 && row.machine.starts_with("aura-agent-"))
        {
            return Err(Error::Fleet);
        }
        self.name = row.machine;
        self.generation = Some(row.generation);
        self.binding = row.binding;
        Ok(self)
    }

    pub(super) async fn target(
        self,
        hubs: &CloudHubs,
        t: Tenant,
        name: &str,
    ) -> Result<Self, Error> {
        let rows = hubs.makings.vm_slots(t).await?;
        match rows.into_iter().find(|r| r.machine == name) {
            Some(row) => self.bind(row),
            None if name == self.name => Ok(self),
            None => Err(Error::Fleet),
        }
    }

}

pub(in crate::routes::fleet) async fn inventory(
    hubs: &CloudHubs,
    t: Tenant,
    subject: &str,
) -> Result<Vec<Value>, Error> {
    let account = || Account::new(t.user_id.to_string(), subject);
    let rows = hubs.makings.vm_slots(t).await?;
    let mut result = Vec::new();
    if !rows.iter().any(|r| r.ordinal == 0) {
        if let Some((vm, _)) = current(hubs, &account()).await? {
            result.push(view(&vm));
        }
    }
    for row in rows {
        if let Some((vm, _)) = current(hubs, &account().bind(row)?).await? {
            result.push(view(&vm));
        }
    }
    Ok(result)
}
