//! How far `/rewind` goes back.

/// What `/rewind` puts back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum RewindScope {
    /// Files the agent changed with its file tools
    Code,
    /// The conversation the model sees
    Chat,
    /// Files and conversation
    #[default]
    Both,
}

impl RewindScope {
    /// Whether files are put back.
    #[must_use]
    pub const fn code(self) -> bool {
        matches!(self, Self::Code | Self::Both)
    }

    /// Whether the conversation is cut back.
    #[must_use]
    pub const fn chat(self) -> bool {
        matches!(self, Self::Chat | Self::Both)
    }

    /// `code`, `chat` or `both`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Code => "code",
            Self::Chat => "chat",
            Self::Both => "both",
        }
    }
}

impl std::str::FromStr for RewindScope {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "code" | "files" => Ok(Self::Code),
            "chat" | "conversation" => Ok(Self::Chat),
            "both" | "all" => Ok(Self::Both),
            other => Err(format!("unknown rewind scope {other:?}")),
        }
    }
}
