//! A file link looked for across checkouts, best first (see `checkouts`):
//! the first that holds the file opens it.
//!
//! In a folder here the first two tiers of the lookup run (`resolve`):
//! one file found opens, several are offered in a menu, none moves on to
//! the next checkout. A cloud machine is asked for what its project's
//! folder here found, else for the path as written; while it answers the
//! file view says it is reading, and a machine that has no such file (or
//! sleeps, or can't be reached) moves on to the next checkout too. Once
//! every checkout missed, the files of the first one with a folder here
//! are listed for the last tier, the end of a path; when that finds
//! nothing either, a notice names every place looked in.
//!
//! A file opens only inside the checkout it was found in: one that
//! leaves it through a symlink is no file there. A machine checks its own
//! paths (`aura-app`'s answer to `ReadAgentFile`).

use super::checkouts::{Checkout, Place, ON_SCREEN};
use super::choose::{Ask, Screen};
use super::resolve::{link_segments, quick, Found};
use super::{fold_dots, FileTarget};
use crate::app::file_view::FileBody;
use crate::app::plan_doc::{is_plan_file, PlanDoc};
use crate::app::{App, DetailView, FileView, NotificationType};
use crate::events::{AgentFileRequest, AgentFileText, UiEvent};
use aura_core_types::media::MediaKind;
use ratatui::layout::Position;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};

/// Longest reason a machine gave that a notice repeats.
const MAX_REASON: usize = 80;

/// A file link being looked for, and the checkouts left to look in.
#[derive(Debug)]
pub(super) struct Hunt {
    target: FileTarget,
    anchor: Option<Position>,
    /// Checkouts not looked in yet, best first
    left: VecDeque<Checkout>,
    /// The first checkout with a folder here, where the last tier lists
    /// the files
    listed_in: Option<Checkout>,
    /// Where it was looked for and not found
    looked: Vec<String>,
    screen: Screen,
}

impl Hunt {
    /// Note that `place` holds no such file.
    fn missed(&mut self, place: String) {
        if !self.looked.contains(&place) {
            self.looked.push(place);
        }
    }
}

/// A file a link asked a machine for, until it answers.
#[derive(Debug)]
pub(crate) struct Reading {
    agent_id: String,
    path: String,
    line: Option<usize>,
    checkout: Checkout,
    /// The look across checkouts it is part of, which goes on when the
    /// machine has no such file
    rest: Option<Box<Hunt>>,
}

impl App {
    /// Look for the file `target` names in the checkouts its owners, the
    /// agent on screen and the project give, best first (see the module's
    /// docs).
    pub(in crate::app) fn open_file_link(&mut self, target: &FileTarget) {
        self.forget_file_wait();
        let left: VecDeque<Checkout> = self.link_checkouts(&target.owners).into();
        let listed_in = left
            .iter()
            .find(|checkout| checkout.folder().is_some())
            .cloned();
        let hunt = Box::new(Hunt {
            target: target.clone(),
            anchor: self.pending.file_link.anchor,
            left,
            listed_in,
            looked: Vec::new(),
            screen: self.screen(),
        });
        self.go_on(hunt);
    }

    /// Look in the checkouts `hunt` has left, until one opens the file or
    /// asks for it; then in the list of files of the first.
    fn go_on(&mut self, mut hunt: Box<Hunt>) {
        while let Some(checkout) = hunt.left.pop_front() {
            match self.look_in(checkout, hunt) {
                Some(rest) => hunt = rest,
                None => return,
            }
        }
        let (Some(segments), Some(checkout)) =
            (link_segments(&hunt.target.path), hunt.listed_in.clone())
        else {
            self.say_no_file(&hunt.target.path, &hunt.looked);
            return;
        };
        let Some(root) = checkout.folder().map(Path::to_path_buf) else {
            return;
        };
        let ask = Ask {
            root,
            checkout,
            target: hunt.target,
            anchor: hunt.anchor,
            looked: hunt.looked,
            screen: hunt.screen,
        };
        self.find_file(ask, segments);
    }

    /// Look for the file in `checkout`: `None` when that opened it, offered
    /// a menu or asked a machine; else `hunt`, with the miss noted.
    fn look_in(&mut self, checkout: Checkout, mut hunt: Box<Hunt>) -> Option<Box<Hunt>> {
        let (path, line) = (hunt.target.path.clone(), hunt.target.line);
        let found = checkout
            .folder()
            .map_or(Found::Nothing, |folder| quick(folder, &path));
        match (&checkout.place, found) {
            (_, Found::Several(paths)) => {
                let ask = self.ask_of(&hunt, checkout);
                self.offer_file_choices(ask, paths);
                None
            }
            (Place::Here(_), Found::One(found)) if self.open_here(&checkout, &found, line) => None,
            (Place::Here(_), _) => {
                hunt.missed(checkout.label);
                Some(hunt)
            }
            (Place::Machine { agent_id, .. }, found) => {
                let asked = match &found {
                    Found::One(found) => found.clone(),
                    _ => path,
                };
                let agent_id = agent_id.clone();
                let at = (agent_id.as_str(), asked.as_str(), line);
                self.read_on_machine(&checkout, at, Some(hunt)).err()?
            }
        }
    }

    /// The menu's lookup of `hunt` in `checkout`.
    fn ask_of(&self, hunt: &Hunt, checkout: Checkout) -> Ask {
        Ask {
            root: checkout.folder().map(Path::to_path_buf).unwrap_or_default(),
            checkout,
            target: hunt.target.clone(),
            anchor: hunt.anchor,
            looked: hunt.looked.clone(),
            screen: hunt.screen.clone(),
        }
    }

    /// Open `path`, which a lookup found in `checkout`: from its folder
    /// here, or asked of its machine. Returns whether it opened or asked.
    pub(super) fn open_found(
        &mut self,
        checkout: &Checkout,
        path: &str,
        line: Option<usize>,
    ) -> bool {
        match &checkout.place {
            Place::Here(_) => self.open_here(checkout, path, line),
            Place::Machine { agent_id, .. } => {
                let agent_id = agent_id.clone();
                let at = (agent_id.as_str(), path, line);
                self.read_on_machine(checkout, at, None).is_ok()
            }
        }
    }

    /// Open `path` of `checkout`'s folder here at 1-based `line`: a plan
    /// as a plan document, any other file in the file view. Nothing opens
    /// for a path that is no file inside the folder.
    fn open_here(&mut self, checkout: &Checkout, path: &str, line: Option<usize>) -> bool {
        let Place::Here(root) = &checkout.place else {
            return false;
        };
        let Some(file) = file_inside(root, path) else {
            return false;
        };
        if is_plan_file(&file) {
            match PlanDoc::load(&file, Some(root)) {
                Ok(doc) => self.open_detail(DetailView::Plan(Box::new(doc))),
                Err(view) => self.open_detail(DetailView::File(view)),
            }
            return true;
        }
        let mut view = FileView::load(&file, Some(root));
        if let Some(line) = line {
            view.jump_to(line.saturating_sub(1));
        }
        whose(&mut view, checkout);
        if view
            .media()
            .is_some_and(|media| media.kind() == MediaKind::Video)
        {
            self.play_media(&view.path, &view.title, MediaKind::Video);
        } else {
            self.open_detail(DetailView::File(Box::new(view)));
        }
        true
    }

    /// Ask `agent_id`'s machine for `path`, showing that it is read until
    /// it answers; `rest` goes on when it has no such file. `Err` hands
    /// `rest` back, the miss noted, when it can't be asked: it sleeps, the
    /// path climbs out of its workspace, or the app is not listening.
    pub(super) fn read_on_machine(
        &mut self,
        checkout: &Checkout,
        (agent_id, path, line): (&str, &str, Option<usize>),
        rest: Option<Box<Hunt>>,
    ) -> Result<(), Option<Box<Hunt>>> {
        let refuse = |why: &str, mut rest: Option<Box<Hunt>>| {
            if let Some(hunt) = &mut rest {
                hunt.missed(format!("{} ({why})", checkout.label));
            }
            Err(rest)
        };
        if self
            .placement_state_of(agent_id)
            .is_some_and(|state| state.asleep)
        {
            return refuse("asleep", rest);
        }
        let Some(path) = machine_path(path) else {
            return refuse("outside its workspace", rest);
        };
        // Media is not read as text: the view says where it plays from.
        if let Some(mut view) = FileView::remote_media(Path::new(&path), None) {
            whose(&mut view, checkout);
            self.open_detail(DetailView::File(Box::new(view)));
            return Ok(());
        }
        let request = AgentFileRequest {
            agent_id: agent_id.to_string(),
            path: path.clone(),
        };
        let asked = (self.link.event_tx.as_ref())
            .is_some_and(|tx| tx.try_send(UiEvent::ReadAgentFile(request)).is_ok());
        if !asked {
            return refuse("not reachable", rest);
        }
        let mut view = FileView::reading(Path::new(&path), None);
        whose(&mut view, checkout);
        self.open_detail(DetailView::File(Box::new(view)));
        self.pending.file_link.reading = Some(Reading {
            agent_id: agent_id.to_string(),
            path,
            line,
            checkout: checkout.clone(),
            rest,
        });
        Ok(())
    }

    /// Show the file a machine read for a link, when its view still waits
    /// for it; a file it doesn't have moves the link on to its next
    /// checkout.
    pub(in crate::app) fn show_agent_file(&mut self, answer: AgentFileText) {
        let reading = &mut self.pending.file_link.reading;
        let Some(reading) = reading
            .take_if(|reading| reading.agent_id == answer.agent_id && reading.path == answer.path)
        else {
            return;
        };
        let path = PathBuf::from(&reading.path);
        let waiting = matches!(
            &self.detail.view,
            Some(DetailView::File(view)) if view.path == path && view.is_reading()
        );
        if !waiting {
            return;
        }
        match (answer.text, reading.rest) {
            (Err(why), Some(mut hunt)) => {
                self.close_detail();
                hunt.missed(format!("{} ({})", reading.checkout.label, short(&why)));
                self.go_on(hunt);
            }
            (text, _) => self.show_read(&path, text, (&reading.checkout, reading.line)),
        }
    }

    /// Show `text`, read of `path` on `checkout`'s machine, at 1-based
    /// `line`: a plan as a plan document, any other file in the file view.
    fn show_read(
        &mut self,
        path: &Path,
        text: Result<String, String>,
        (checkout, line): (&Checkout, Option<usize>),
    ) {
        let mut view = FileView::read(path, None, text);
        if let Some(line) = line {
            view.jump_to(line.saturating_sub(1));
        }
        if let (true, FileBody::Text(text)) = (is_plan_file(path), &view.body) {
            let mut doc = PlanDoc::parse(text, path, &view.title);
            self.follow_listed_plan(&mut doc);
            self.detail.view = Some(DetailView::Plan(Box::new(doc)));
            return;
        }
        whose(&mut view, checkout);
        self.detail.view = Some(DetailView::File(Box::new(view)));
    }

    /// Say there is no file `path` in any of the places `looked` names.
    pub(super) fn say_no_file(&mut self, path: &str, looked: &[String]) {
        let places = match looked {
            [] => ON_SCREEN.to_string(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
        };
        self.notifications.show(Some((
            format!("No file {path} in {places}"),
            NotificationType::Warning,
        )));
    }
}

/// Title `view` with whose checkout it is from, when not the agent on
/// screen's: `src/a.rs · RUS765's checkout`.
fn whose(view: &mut FileView, checkout: &Checkout) {
    if !checkout.on_screen {
        view.title = format!("{} \u{b7} {}", view.title, checkout.label);
    }
}

/// `path` of `root` when it is a file inside it, resolved through any
/// symlink.
fn file_inside(root: &Path, path: &str) -> Option<PathBuf> {
    let full = root.join(path);
    let (file, root) = (full.canonicalize().ok()?, root.canonicalize().ok()?);
    (file.starts_with(&root) && file.is_file()).then_some(full)
}

/// `path` as a machine is asked for it: an absolute one as written (the
/// machine checks it is inside its workspace), a relative one with its
/// dots folded; `None` for one whose `..` climbs out.
fn machine_path(path: &str) -> Option<String> {
    let written = Path::new(path);
    if written.is_absolute() {
        return Some(path.to_string());
    }
    let folded = fold_dots(written)?;
    let folded = folded.to_str()?.replace('\\', "/");
    (!folded.is_empty()).then_some(folded)
}

/// The first line of `why`, at most [`MAX_REASON`] characters.
fn short(why: &str) -> String {
    let line = why.lines().next().unwrap_or_default().trim();
    match line.char_indices().nth(MAX_REASON) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_string(),
    }
}
