//! A boxd secret bound to the hosts it may be sent to.

/// A boxd secret bound to the hosts it may be sent to: machines listing
/// it hold only a `bxds_` placeholder, and boxd's egress proxy puts the
/// value into requests to `domains`.
#[derive(Clone, PartialEq, Eq)]
pub struct HostSecret {
    /// Secret name.
    pub name: String,
    /// Its value; never logged.
    pub value: zeroize::Zeroizing<String>,
    /// Hosts it may be sent to (`api.anthropic.com`).
    pub domains: Vec<String>,
    /// Parts of a request it is replaced in (`headers`); empty = all.
    pub replace_in: Vec<String>,
}

impl std::fmt::Debug for HostSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostSecret")
            .field("name", &self.name)
            .field("domains", &self.domains)
            .field("replace_in", &self.replace_in)
            .finish_non_exhaustive()
    }
}
