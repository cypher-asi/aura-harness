//! The search row at the top of every agents-panel tab: what is typed in
//! each tab's search, which one keys go to, and where it was drawn.
//!
//! Each searchable list ([`SearchList`]) keeps its own query while
//! another tab is in front, the vault's apart from INTEGRATIONS'. A list
//! shows the items whose name holds the query, ignoring case and the
//! blanks around it ([`ListSearch::needle`], [`name_matches`]); an empty
//! query shows them all. While a query filters a list, the folded
//! projects, groups and days in it are searched and shown open, without
//! changing what is folded.
//!
//! Keys and the pointer reach the search through `input`.

mod input;
#[cfg(test)]
mod tests;

use super::{AgentsTab, App};
use ratatui::layout::{Position, Rect};

/// A list with a search row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SearchList {
    Channels,
    Projects,
    Roster,
    Workflows,
    Bench,
    Integrations,
    Archive,
    Vault,
}

impl SearchList {
    /// Every searchable list, in [`Self::slot`] order.
    const ALL: [Self; 8] = [
        Self::Channels,
        Self::Projects,
        Self::Roster,
        Self::Workflows,
        Self::Bench,
        Self::Integrations,
        Self::Archive,
        Self::Vault,
    ];

    /// What the search row says while nothing is typed.
    pub(crate) const fn placeholder(self) -> &'static str {
        match self {
            Self::Channels => "Search channels",
            Self::Projects => "Search projects",
            Self::Roster => "Search agents",
            Self::Workflows => "Search workflows",
            Self::Bench => "Search benchmarks",
            Self::Integrations => "Search integrations",
            Self::Archive => "Search archive",
            Self::Vault => "Search secrets",
        }
    }

    /// Its place among [`Self::ALL`].
    pub(in crate::app) fn slot(self) -> usize {
        Self::ALL.iter().position(|&list| list == self).unwrap_or(0)
    }
}

/// What is typed in one list's search.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ListSearch {
    /// The query as typed
    pub(crate) text: String,
    /// The caret, a byte offset into `text` on a char boundary
    pub(crate) caret: usize,
    /// What of it is selected (Ctrl+A)
    pub(crate) selection: Option<crate::app::line_select::LineSelection>,
}

impl ListSearch {
    /// What a name must hold to be shown: the query without the blanks
    /// around it, in lower case; `None` while that is empty.
    pub(crate) fn needle(&self) -> Option<String> {
        let trimmed = self.text.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_lowercase())
    }
}

/// Whether `name` holds `needle` (a [`ListSearch::needle`]), ignoring
/// case.
pub(crate) fn name_matches(needle: &str, name: &str) -> bool {
    name.to_lowercase().contains(needle)
}

/// The indices of `items` whose name holds `needle`, all of them without
/// one.
pub(crate) fn shown_indices<T>(
    items: &[T],
    needle: Option<&str>,
    name: impl Fn(&T) -> &str,
) -> Vec<usize> {
    (0..items.len())
        .filter(|&index| needle.is_none_or(|needle| name_matches(needle, name(&items[index]))))
        .collect()
}

/// Where the highlight at item `selected` of a list `len` long is among
/// the `shown` items, for keeping it in view: past the last shown on the
/// list's "new" row (`len`), the top when the search hides it.
pub(crate) fn shown_position(shown: &[usize], selected: usize, len: usize) -> usize {
    if selected >= len {
        return shown.len();
    }
    shown
        .iter()
        .position(|&index| index == selected)
        .unwrap_or(0)
}

/// Every list's search and the one keys go to.
#[derive(Debug, Default)]
pub(crate) struct Searches {
    /// Each list's query, by [`SearchList::slot`]
    pub(in crate::app) queries: [ListSearch; SearchList::ALL.len()],
    /// The list whose search keys go to
    pub(in crate::app) focused: Option<SearchList>,
}

impl App {
    /// The list with a search row the agents panel shows: its tab's, the
    /// vault's while it is open, none on the vault's audit.
    #[must_use]
    pub(crate) fn searched_list(&self) -> Option<SearchList> {
        Some(match self.agents_tab {
            AgentsTab::Channels => SearchList::Channels,
            AgentsTab::Projects => SearchList::Projects,
            AgentsTab::Roster => SearchList::Roster,
            AgentsTab::Workflows => SearchList::Workflows,
            AgentsTab::Bench => SearchList::Bench,
            AgentsTab::Archive => SearchList::Archive,
            AgentsTab::Integrations if self.vault_shows_audit() => return None,
            AgentsTab::Integrations if self.vault_open() => SearchList::Vault,
            AgentsTab::Integrations => SearchList::Integrations,
        })
    }

    /// What is typed in `list`'s search.
    #[must_use]
    pub(crate) fn list_search(&self, list: SearchList) -> &ListSearch {
        &self.searches.queries[list.slot()]
    }

    /// What `list`'s names must hold to be shown, `None` showing all.
    #[must_use]
    pub(crate) fn search_needle(&self, list: SearchList) -> Option<String> {
        self.list_search(list).needle()
    }

    /// Whether keys go to `list`'s search.
    #[must_use]
    pub(crate) fn search_focused(&self, list: SearchList) -> bool {
        self.searches.focused == Some(list)
    }

    /// Whether keys go to the search row of the list on screen: its caret
    /// is the cursor then, and the chat input shows none.
    #[must_use]
    pub fn typing_in_search(&self) -> bool {
        self.searches
            .focused
            .is_some_and(|list| self.searched_list() == Some(list))
    }

    /// `list`'s search row as drawn: its placeholder, what is typed and
    /// the caret while keys go to it.
    #[must_use]
    pub(crate) fn search_field(&self, list: SearchList) -> crate::components::SearchField {
        let search = self.list_search(list);
        let selection = crate::app::line_select::selected(
            &search.text,
            search.caret,
            search.selection.as_ref(),
        );
        crate::components::SearchField::new(list.placeholder())
            .with_query(search.text.clone(), search.caret, self.search_focused(list))
            .with_selection(selection)
            .with_start(self.field_start(crate::app::FieldId::Search(list)))
    }

    /// The screen cell of the `+` at the end of the search row drawn last
    /// frame, for a test or a front end to press: `None` before one is
    /// drawn or when it is too narrow for one.
    #[doc(hidden)]
    #[must_use]
    pub fn list_search_add_cell(&self) -> Option<(u16, u16)> {
        let area = self.areas.list_search?;
        let field = crate::components::SearchField::new("").with_add(false);
        let columns = field.button_columns(usize::from(area.width))?;
        let x = area.x.checked_add(u16::try_from(columns.start).ok()?)?;
        Some((x, area.y))
    }

    /// Record where the shown list's search row was drawn this frame,
    /// and the cell its caret stands in while keys go to it.
    pub(crate) fn set_search_area(&mut self, area: Rect, caret: Option<Position>) {
        self.areas.list_search = Some(area);
        self.areas.list_search_caret = caret;
    }

    /// The screen cell of the search row's caret as last drawn, while keys
    /// go to the search: where the cursor goes in place of the chat
    /// input's, so it blinks as that one does.
    #[must_use]
    pub fn search_caret_cell(&self) -> Option<Position> {
        self.areas
            .list_search_caret
            .filter(|_| self.typing_in_search())
    }

    /// Send keys to the shown list's search, the caret at the end of what
    /// is typed.
    pub(in crate::app) fn focus_list_search(&mut self) {
        let Some(list) = self.searched_list() else {
            return;
        };
        self.searches.focused = Some(list);
        let search = &mut self.searches.queries[list.slot()];
        search.caret = search.text.len();
    }

    /// Keys stop going to the search; what is typed stays.
    pub(in crate::app) fn leave_list_search(&mut self) {
        self.searches.focused = None;
    }

    /// Set what `list`'s search holds, the caret at its end, and show the
    /// list from its top, filtered by it.
    pub(crate) fn set_list_search(&mut self, list: SearchList, text: &str) {
        let search = &mut self.searches.queries[list.slot()];
        search.text = text.to_owned();
        search.caret = search.text.len();
        search.selection = None;
        self.list_search_changed(list);
    }

    /// `list`'s query changed: filter it again and show it from its top.
    pub(in crate::app) fn list_search_changed(&mut self, list: SearchList) {
        match list {
            SearchList::Channels => {
                let needle = self.search_needle(list);
                self.channels.filter_by(needle);
                self.channels.scroll = 0;
            }
            SearchList::Projects => self.project_list.scroll = 0,
            SearchList::Roster => self.definitions.scroll = 0,
            SearchList::Workflows => self.workflows.scroll = 0,
            SearchList::Bench => self.bench.list_scroll = 0,
            SearchList::Integrations => self.integrations.scroll = 0,
            SearchList::Archive => self.archived.scroll = 0,
            SearchList::Vault => self.integrations.vault.scroll = 0,
        }
    }
}
