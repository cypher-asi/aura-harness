//! The fields of the channel form.

/// A field of the form, in the order Tab walks them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum ChannelField {
    /// Short unique name the channel is addressed by
    #[default]
    Slug,
    /// What the channel is called
    Title,
    /// What the channel is for
    Description,
    /// The project the channel's agents work in
    Project,
    /// Where the members the channel starts run
    Placement,
}

impl ChannelField {
    /// Every field, top to bottom.
    pub(crate) const ALL: [Self; 5] = [
        Self::Slug,
        Self::Title,
        Self::Description,
        Self::Project,
        Self::Placement,
    ];

    /// What the field's label reads.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Slug => "Slug",
            Self::Title => "Title",
            Self::Description => "Description",
            Self::Project => "Project",
            Self::Placement => "Agents run",
        }
    }

    /// Where the field's text is kept, for the fields that are text.
    pub(crate) const fn text_index(self) -> Option<usize> {
        match self {
            Self::Slug => Some(0),
            Self::Title => Some(1),
            Self::Description => Some(2),
            Self::Project | Self::Placement => None,
        }
    }

    /// Its row in the form, top to bottom.
    pub(crate) const fn index(self) -> usize {
        match self {
            Self::Slug => 0,
            Self::Title => 1,
            Self::Description => 2,
            Self::Project => 3,
            Self::Placement => 4,
        }
    }

    /// The field on row `index`.
    pub(crate) fn from_index(index: usize) -> Option<Self> {
        Self::ALL.get(index).copied()
    }
}
