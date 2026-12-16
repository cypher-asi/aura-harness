//! The channel form: the search row's "+" opens it to make a channel, and the
//! channel menu's "Edit channel" opens it on a channel to change it.
//! Its fields are a slug, a title and a description, each a line edited
//! as the input line is (see [`edit_line`]), then the folder the
//! channel's agents work in ("Folder": a chooser of the session's
//! projects, by name, between an empty choice and "New project"; on the
//! desktop it offers the projects of other tabs too), then, for a new
//! channel, its repo ("Repo" and "Repo URL", `repo`), and where the
//! members it starts run ("Agents run": locally or in the cloud). Editing
//! a channel shows no repo and adds a last field, "Target branch": the
//! branch the channel's merge queue lands on, its members ship to and the
//! local git agent follows; left empty it is detected (origin's default
//! branch, else `main`), and the empty line shows what it detects. The
//! session applies it to the channel's repo (`aura-app`,
//! `event_loop::channel_target`). A new channel's form leaves it out and
//! the channel detects its branch; setting it there is a follow-up of the
//! standard create modal. Which fields a form shows, on which rows, is
//! [`ChannelForm::rows`].
//!
//! It opens through the dialog host (`form_modal`), so its keys, focus
//! order, buttons and checks are those of every dialog (`zui::kit::modal`):
//! Tab, Down or Enter go on through the fields, Cancel and Confirm, and
//! Left, Right or Space cycle the folder, the repo and where agents run.
//! Enter on "New project" opens the folder browser the projects list
//! uses. Esc there, or a press off it, returns to the form. A picked
//! folder opens its project without leaving the form, which selects the
//! project the session names for it (the folder's own, or one whose
//! folder holds it) once it is listed. Enter on the last field (Agents
//! run) confirms, and so does Ctrl+Enter from any field; on "New
//! project", before that project exists, the form stays and sends
//! nothing. Esc closes it and sends nothing, as does a press off it.
//!
//! The slug must match `[a-z0-9-]{1,40}`. Uppercase letters typed into it
//! are lowercased as they are typed, so `Release` becomes `release`; any
//! other character is kept, so the form can say why the slug is refused.
//! The slug of another listed channel is refused too. A refused slug
//! says so under it, and a submit with one sends nothing and puts the
//! cursor back in the slug. An empty title becomes the slug.
//!
//! # A new channel's defaults
//!
//! - **No folder.** The folder chooser starts on its empty choice, which
//!   reads [`CHOOSE_FOLDER`] with [`FOLDER_HINT`] under it. A new channel
//!   needs a folder: a submit without one, or while "New project" waits
//!   for its project, sends nothing and puts the cursor on the folder,
//!   which from then on says [`FOLDER_REQUIRED`] while it has none (not
//!   before, so the form does not open in red). The project of the agent
//!   on screen is not preselected.
//! - **No repo.** The Repo chooser starts on "None", which sends
//!   [`ChannelRepoSetup::None`]: the folder is used as it is, as every
//!   channel's was before there was a choice. "Existing repo" and "New
//!   repo" enable the Repo URL ([`crate::events::parse_repo_url`]: a
//!   refused one says why under it and blocks the submit) and send
//!   [`ChannelRepoSetup::Existing`] or [`ChannelRepoSetup::Init`]. What
//!   the session does with them (clone, link, use as is, `git init`) is
//!   documented in `aura-app`'s `event_loop::channels::repo_setup`.
//! - **In the cloud.** Agents run in the cloud unless the user flips the
//!   choice to "Locally". Machines start from the folder, which a new
//!   channel always has.
//!
//! The choices follow the projects list while the form is open; a chosen
//! project that drops out of it falls back to the empty choice.
//!
//! Submitting a new channel sends [`UiEvent::CreateChannel`] and closes
//! the form; the session sets up its repo, then makes and opens it.
//!
//! Editing a channel can change its slug too, with the same checks; the
//! form opens on the title, and the slug is a Shift+Tab away. The
//! session has the last
//! word: a slug another channel has, or had before a rename (an old slug
//! keeps leading to its channel), comes back as
//! [`ChannelCommand::SlugRefused`](crate::events::ChannelCommand). The
//! app keeps a copy of the edit it sent, and reopens it on the slug with
//! the reason under it and every other field as typed; with no such copy
//! for that channel, or another dialog open, the reason shows as an
//! error notice. The channel's own project stays a choice even when the
//! projects list leaves it out, so saving without touching it keeps it.
//! An empty title keeps the one the channel has. Submitting sends
//! [`UiEvent::UpdateChannel`] with every field, so "None" clears the
//! project, but agents run in the cloud only in a project: a submit with
//! "In the cloud" and none puts the cursor on the folder. Where agents run applies to the members the channel starts
//! from then on; the ones it has stay where they are.

use super::form_modal::FieldText;
#[cfg(doc)]
use crate::events::ChannelRepoSetup;
use crate::events::{
    ChannelProjectView, ChannelSummary, ProjectSummary, TargetBranchView, UiEvent,
};
use crate::host::PlacementView;
pub(crate) use field::ChannelField;
pub(crate) use modal::placement_name;
pub(crate) use repo::RepoPick;
use std::path::{Path, PathBuf};

/// Longest slug, in characters.
const MAX_SLUG: usize = 40;

/// What the form says under a slug it refuses.
pub(crate) const SLUG_HINT: &str = "lowercase letters, digits and -, up to 40";

/// What the form says under "New project" before a folder is picked.
pub(crate) const NEW_PROJECT_HINT: &str = "Enter picks a folder";

/// What a new channel's folder chooser reads while it has no folder.
pub(crate) const CHOOSE_FOLDER: &str = "Choose a folder";

/// What a new channel's folder chooser says under it while it has none.
pub(crate) const FOLDER_HINT: &str = "Browse folders or choose a listed project";

/// What a new channel's folder chooser says once a submit without a
/// folder was refused.
pub(crate) const FOLDER_REQUIRED: &str = "A channel needs a folder";

/// What the project chooser is on.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum ProjectPick {
    /// No project
    #[default]
    None,
    /// A listed project, by id
    Listed(String),
    /// Make one by picking its folder
    New,
}

/// What the form does on submit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum FormMode {
    /// Make a new channel
    #[default]
    Create,
    /// Change an existing channel
    Edit {
        /// Channel id
        channel_id: String,
        /// Its slug when the form opened
        slug: String,
        /// Its title, kept when the title field is left empty
        title: String,
        /// Its project, kept as a choice even if the projects list
        /// leaves it out
        project: Option<ChannelProjectView>,
    },
}

/// The channel form's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ChannelForm {
    /// Whether it makes or changes a channel
    mode: FormMode,
    /// Slug, title, description, target branch and repo URL, by
    /// [`ChannelField::text_index`]
    fields: [FieldText; 5],
    /// Projects it offers besides "None" and "New project", in order
    choices: Vec<ChannelProjectView>,
    /// Which project is chosen
    pick: ProjectPick,
    /// A browsed subdirectory; listed choices use the project root.
    working_folder: Option<PathBuf>,
    /// Worktree root reported for the current New Channel folder selection.
    pub(super) detected_checkout: Option<PathBuf>,
    /// Selection identity echoed by the asynchronous checkout probe.
    checkout_probe: Option<(u64, PathBuf)>,
    /// A matching reply must arrive before creation can use the repo choice.
    checking_folder: bool,
    /// Folder of a project just asked for, until that project is listed
    pending_folder: Option<PathBuf>,
    /// The project the session opened for [`Self::pending_folder`], once
    /// it said which: only accepted once its listed directory matches
    pending_project: Option<String>,
    /// Where the members the channel starts run
    placement: PlacementView,
    /// The target branch its repo resolves now, for a channel edited
    target: Option<TargetBranchView>,
    /// How a new channel's folder gets its repo
    repo: RepoPick,
    /// Whether a submit was tried, so a missing folder says so
    submit_tried: bool,
    /// The slugs of the other listed channels, refused as they are typed
    taken: Vec<String>,
    /// A slug the session refused, and why, said while it is typed
    refused: Option<(String, String)>,
}

/// What the form says under the slug of another listed channel.
pub(crate) fn taken_reason(slug: &str) -> String {
    format!("#{slug} is another channel's slug")
}

/// The projects list as the form offers it.
fn listed_choices(projects: &[ProjectSummary]) -> Vec<ChannelProjectView> {
    projects
        .iter()
        .map(|project| ChannelProjectView {
            id: project.id.clone(),
            name: project.name.clone(),
            folder: project.folder.clone(),
            github: None,
        })
        .collect()
}

impl ChannelForm {
    /// An empty form for a new channel offering `projects`: no folder
    /// and no repo chosen, and agents running in the cloud.
    fn create(projects: &[ProjectSummary]) -> Self {
        let mut form = Self {
            placement: PlacementView::Cloud,
            ..Self::default()
        };
        form.set_projects(projects);
        form
    }

    /// A form filled from `channel`, to change it.
    fn edit(channel: &ChannelSummary, projects: &[ProjectSummary]) -> Self {
        let mut form = Self {
            mode: FormMode::Edit {
                channel_id: channel.id.clone(),
                slug: channel.slug.clone(),
                title: channel.title.clone(),
                project: channel.project.clone(),
            },
            fields: [
                FieldText::at_end(&channel.slug),
                FieldText::at_end(&channel.title),
                FieldText::at_end(&channel.description),
                FieldText::at_end(channel.target_branch.as_deref().unwrap_or_default()),
                FieldText::default(),
            ],
            pick: channel
                .project
                .as_ref()
                .map_or(ProjectPick::None, |project| {
                    ProjectPick::Listed(project.id.clone())
                }),
            working_folder: channel.working_folder.clone(),
            placement: channel.placement,
            target: channel.target.clone(),
            ..Self::default()
        };
        form.set_projects(projects);
        form
    }

    /// The target branch its repo resolves now, for a channel edited.
    pub(crate) const fn target(&self) -> Option<&TargetBranchView> {
        self.target.as_ref()
    }

    /// Whether it makes or changes a channel.
    pub(crate) const fn mode(&self) -> &FormMode {
        &self.mode
    }

    /// Whether it changes an existing channel.
    pub(crate) const fn is_edit(&self) -> bool {
        matches!(self.mode, FormMode::Edit { .. })
    }

    /// Text typed into `field`; empty for the choosers, which are no text.
    pub(crate) fn text(&self, field: ChannelField) -> &str {
        self.field(field).map_or("", |field| field.text.as_str())
    }

    /// What of `field`'s text is selected, as bytes of [`Self::text`].
    #[cfg(test)]
    pub(crate) fn selection(&self, field: ChannelField) -> Option<std::ops::Range<usize>> {
        let field = self.field(field)?;
        super::line_select::selected(&field.text, field.cursor, field.selection.as_ref())
    }

    /// The chosen project; `None` for "None" and for "New project".
    pub(crate) fn project(&self) -> Option<&ChannelProjectView> {
        let ProjectPick::Listed(id) = &self.pick else {
            return None;
        };
        self.choices.iter().find(|choice| choice.id == *id)
    }

    /// Effective folder for rendering and for the checkout probe.
    fn selected_folder(&self) -> Option<&Path> {
        self.pending_folder()
            .or(self.working_folder.as_deref())
            .or_else(|| self.project().map(|p| Path::new(&p.folder)))
    }

    /// Whether the chooser is on "New project".
    pub(crate) const fn is_new_project(&self) -> bool {
        matches!(self.pick, ProjectPick::New)
    }

    /// What the chooser shows: "New project", the project's name, or,
    /// with neither, [`CHOOSE_FOLDER`] for a new channel and "None" for
    /// one being edited.
    pub(crate) fn project_label(&self) -> &str {
        if self.is_new_project() {
            "New project"
        } else if let Some(project) = self.project() {
            project.name.as_str()
        } else if self.is_edit() {
            "None"
        } else {
            CHOOSE_FOLDER
        }
    }

    /// Whether a new channel's submit was refused for want of a folder,
    /// and it still has none: the folder then says [`FOLDER_REQUIRED`].
    pub(crate) fn folder_missing(&self) -> bool {
        self.submit_tried && !self.is_edit() && self.project().is_none() && !self.is_new_project()
    }

    /// Folder of a project just asked for, until that project is listed.
    pub(crate) fn pending_folder(&self) -> Option<&Path> {
        self.pending_folder.as_deref()
    }

    /// Where the members the channel starts run.
    pub(crate) const fn placement(&self) -> PlacementView {
        self.placement
    }

    /// Whether agents are to run in the cloud with no project to work
    /// in, which the form refuses.
    pub(crate) fn cloud_without_project(&self) -> bool {
        self.placement == PlacementView::Cloud && self.project().is_none()
    }

    /// Whether `field` takes the cursor: all but the repo URL while no
    /// repo is chosen.
    pub(crate) fn is_focusable(&self, field: ChannelField) -> bool {
        match field {
            ChannelField::Repo => self.detected_checkout.is_none(),
            ChannelField::RepoUrl => self.repo_url_enabled(),
            _ => true,
        }
    }

    /// Whether it edits channel `channel_id`.
    pub(crate) fn edits(&self, channel_id: &str) -> bool {
        matches!(&self.mode, FormMode::Edit { channel_id: id, .. } if id == channel_id)
    }

    /// Refuse the slugs of the other listed channels, `taken`.
    pub(crate) fn set_taken(&mut self, taken: Vec<String>) {
        self.taken = taken;
    }

    /// The session refused `slug` for `reason`: say so while it is typed.
    pub(crate) fn refuse_slug(&mut self, slug: String, reason: String) {
        self.refused = Some((slug, reason));
    }

    /// Why the slug typed is refused, if it is: malformed, refused by
    /// the session, or another listed channel's. Nothing while empty.
    pub(crate) fn slug_refusal(&self) -> Option<String> {
        let slug = self.text(ChannelField::Slug);
        if slug.is_empty() {
            return None;
        }
        if !is_valid_slug(slug) {
            return Some(SLUG_HINT.to_string());
        }
        match &self.refused {
            Some((refused, reason)) if refused == slug => Some(reason.clone()),
            _ => self
                .taken
                .iter()
                .any(|t| t == slug)
                .then(|| taken_reason(slug)),
        }
    }

    /// Whether the slug typed so far would be taken.
    pub(crate) fn slug_is_valid(&self) -> bool {
        is_valid_slug(self.text(ChannelField::Slug))
    }

    pub(super) fn field(&self, field: ChannelField) -> Option<&FieldText> {
        self.fields.get(field.text_index()?)
    }

    pub(super) fn field_mut(&mut self, field: ChannelField) -> Option<&mut FieldText> {
        self.fields.get_mut(field.text_index()?)
    }

    /// The event the form sends, or the field to fix first: the slug
    /// while it is empty or refused, a new channel's folder while it has none (or
    /// "New project" has no project yet), its repo URL while that is
    /// refused, and, editing, the project while "New project" has none
    /// yet or agents are to run in the cloud without one.
    pub(super) fn submission(&self) -> Result<UiEvent, ChannelField> {
        if self.checking_folder {
            return Err(ChannelField::Project);
        }
        let repo = self.checked_repo()?;
        let typed_title = self.text(ChannelField::Title).trim();
        let description = self.text(ChannelField::Description).trim().to_string();
        let project_id = self.project().map(|project| project.id.clone());
        let placement = self.placement;
        let target_branch = Some(self.text(ChannelField::TargetBranch).trim().to_string())
            .filter(|branch| !branch.is_empty());
        let slug = self.text(ChannelField::Slug).to_string();
        Ok(match &self.mode {
            FormMode::Create => {
                let title = match typed_title {
                    "" => slug.clone(),
                    title => title.to_string(),
                };
                UiEvent::CreateChannel {
                    slug,
                    title,
                    description,
                    project_id,
                    working_folder: self.working_folder.clone(),
                    placement,
                    // A new channel's form has no target branch field.
                    target_branch: None,
                    repo,
                }
            }
            FormMode::Edit {
                channel_id, title, ..
            } => {
                let title = match (typed_title, title.trim()) {
                    ("", "") => slug.clone(),
                    ("", _) => title.clone(),
                    (typed, _) => typed.to_string(),
                };
                UiEvent::UpdateChannel {
                    channel_id: channel_id.clone(),
                    slug,
                    title,
                    description,
                    project_id,
                    working_folder: self.working_folder.clone(),
                    placement,
                    target_branch,
                }
            }
        })
    }
}

impl ChannelForm {
    /// The repo to send once every field is good, else the field to fix
    /// first, in the order [`Self::submission`] says.
    fn checked_repo(&self) -> Result<crate::events::ChannelRepoSetup, ChannelField> {
        if !self.slug_is_valid() || self.slug_refusal().is_some() {
            return Err(ChannelField::Slug);
        }
        if !self.is_edit() && self.project().is_none() {
            return Err(ChannelField::Project);
        }
        let repo = self.repo_setup().map_err(|_| ChannelField::RepoUrl)?;
        if self.is_new_project() || self.cloud_without_project() {
            return Err(ChannelField::Project);
        }
        Ok(repo)
    }
}

/// Registry roots are canonical; unavailable paths may only be compared
/// lexically when they contain no unresolved parent components.
fn comparable_path(path: &Path) -> Option<PathBuf> {
    if path.as_os_str().is_empty() {
        return None;
    }
    path.canonicalize().ok().or_else(|| {
        (!path
            .components()
            .any(|c| c == std::path::Component::ParentDir))
        .then(|| path.to_owned())
    })
}

/// Whether `slug` matches `[a-z0-9-]{1,40}`.
pub(crate) fn is_valid_slug(slug: &str) -> bool {
    (1..=MAX_SLUG).contains(&slug.len())
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

mod app;
mod chooser;
#[cfg(test)]
mod create_tests;
mod field;
mod modal;
#[cfg(test)]
mod rename_tests;
mod repo;
#[cfg(test)]
mod tests;
