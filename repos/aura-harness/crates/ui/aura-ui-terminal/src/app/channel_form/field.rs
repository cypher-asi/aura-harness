//! The fields of the channel form.

/// A field of the form. Which ones a form shows, and on which rows,
/// depends on whether it makes or changes a channel ([`Self::CREATE`],
/// [`Self::EDIT`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum ChannelField {
    /// Short unique name the channel is addressed by
    #[default]
    Slug,
    /// What the channel is called
    Title,
    /// What the channel is for
    Description,
    /// The project, and so the folder, the channel's agents work in
    Project,
    /// How a new channel's folder gets its repo: none, an existing one, or
    /// a new one. Only when making a channel.
    Repo,
    /// The repo's URL: the one to use, or the new one's `origin`. Only
    /// when making a channel, and disabled while [`Self::Repo`] is none.
    RepoUrl,
    /// Where the members the channel starts run
    Placement,
    /// The branch its merge queue lands on; empty detects it. Last, and
    /// only when editing a channel: a new channel detects it.
    TargetBranch,
}

impl ChannelField {
    /// The rows of a new channel's form, top to bottom: all but the
    /// target branch, which a new channel detects (setting it there is a
    /// follow-up of the standard create modal).
    pub(crate) const CREATE: [Self; 7] = [
        Self::Slug,
        Self::Title,
        Self::Description,
        Self::Project,
        Self::Repo,
        Self::RepoUrl,
        Self::Placement,
    ];

    /// The rows of the form changing a channel, top to bottom: all but
    /// the repo, which is set up only when a channel is made.
    pub(crate) const EDIT: [Self; 6] = [
        Self::Slug,
        Self::Title,
        Self::Description,
        Self::Project,
        Self::Placement,
        Self::TargetBranch,
    ];

    /// What the field's label reads.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Slug => "Slug",
            Self::Title => "Title",
            Self::Description => "Description",
            Self::Project => "Folder",
            Self::Repo => "Repo",
            Self::RepoUrl => "Repo URL",
            Self::TargetBranch => "Target branch",
            Self::Placement => "Agents run",
        }
    }

    /// Where the field's text is kept, for the fields that are text.
    pub(crate) const fn text_index(self) -> Option<usize> {
        match self {
            Self::Slug => Some(0),
            Self::Title => Some(1),
            Self::Description => Some(2),
            Self::TargetBranch => Some(3),
            Self::RepoUrl => Some(4),
            Self::Project | Self::Repo | Self::Placement => None,
        }
    }
}

impl super::ChannelForm {
    /// Its fields, top to bottom: [`ChannelField::EDIT`] while it changes
    /// a channel, else [`ChannelField::CREATE`].
    pub(crate) fn rows(&self) -> &'static [ChannelField] {
        if self.is_edit() {
            &ChannelField::EDIT
        } else {
            &ChannelField::CREATE
        }
    }

    /// The field on row `row`.
    pub(crate) fn field_at(&self, row: usize) -> Option<ChannelField> {
        self.rows().get(row).copied()
    }

    /// The row `field` is on; the first row for a field it doesn't show.
    pub(crate) fn row_of(&self, field: ChannelField) -> usize {
        self.rows()
            .iter()
            .position(|shown| *shown == field)
            .unwrap_or_default()
    }
}
