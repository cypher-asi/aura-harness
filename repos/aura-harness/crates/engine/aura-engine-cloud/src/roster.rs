//! Who is in the boxd org a desktop places machines in, and who the
//! desktop's own key acts as (`Whoami`, `GetOrgMembers`): what
//! `aura cloud activate` names before it makes the hub
//! (`docs/aura-in-the-cloud.md` P6a, "Private and isolated, in the org
//! Aura already uses").

use async_trait::async_trait;

use crate::error::CloudResult;

/// One member of the org, as boxd lists them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrgMember {
    /// boxd's user id.
    pub user_id: String,
    /// `owner`, `admin` or `member`.
    pub role: String,
    /// A name to show: their display name, else their GitHub username;
    /// `""` when they have neither.
    pub name: String,
}

impl OrgMember {
    /// The member as the user reads it: their name (else their id) and
    /// role.
    #[must_use]
    pub fn describe(&self) -> String {
        let who = if self.name.is_empty() {
            &self.user_id
        } else {
            &self.name
        };
        format!("{who} ({})", self.role)
    }
}

/// boxd's roster calls, made with the key a client holds, in the org it
/// places machines in.
#[async_trait]
pub trait OrgRoster: Send + Sync {
    /// The user the key acts as (`Whoami`).
    ///
    /// # Errors
    /// boxd refused or couldn't be reached.
    async fn caller(&self) -> CloudResult<String>;

    /// The org's members (`GetOrgMembers`).
    ///
    /// # Errors
    /// boxd refused or couldn't be reached.
    async fn org_members(&self) -> CloudResult<Vec<OrgMember>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_reads_as_their_name_else_their_id() {
        let named = OrgMember {
            user_id: "u-1".into(),
            role: "admin".into(),
            name: "Ada".into(),
        };
        assert_eq!(named.describe(), "Ada (admin)");
        let unnamed = OrgMember {
            name: String::new(),
            ..named
        };
        assert_eq!(unnamed.describe(), "u-1 (admin)");
    }
}
