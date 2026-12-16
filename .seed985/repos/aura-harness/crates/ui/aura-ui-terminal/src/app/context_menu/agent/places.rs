//! Where the agent menu opens: a member's row in a channel's MEMBERS, an
//! agent's code or avatar in the chat, and the bar over an agent's chat.

use crate::app::context_menu::RowMenu;
use crate::app::{contains, App};
use crate::events::ProgrammedAgent;

impl App {
    /// A right click on a channel's MEMBERS: highlight the member under
    /// the pointer and give its menu. A programmed agent's row gives its
    /// instance's menu (Open, Stop); a section or day heading none.
    pub(in crate::app) fn channel_member_menu_at(
        &mut self,
        column: u16,
        row: u16,
    ) -> Option<RowMenu> {
        let index = self.channel_member_row_at(column, row)?;
        let member = self.channel_member_at(index)?;
        let menu = match member.system {
            Some(agent) => {
                let code = member.code.clone();
                self.system_member_menu(agent, code.as_deref())?
            }
            None => self.agent_menu(&member.id.clone())?,
        };
        self.select_channel_member(index);
        Some(menu)
    }

    /// The menu of a programmed agent's instance listed in MEMBERS: the
    /// instance with its `code`, else the open channel's of its kind.
    fn system_member_menu(&self, agent: ProgrammedAgent, code: Option<&str>) -> Option<RowMenu> {
        let channel = self.open_channel()?.id.clone();
        let by_code = code.and_then(|code| self.programmed_instance(code));
        let instance = by_code.or_else(|| self.programmed_instance_in(agent, &channel))?;
        let code = instance.code.clone();
        let index = (self.programmed_instances().iter()).position(|i| i.code == code)?;
        self.instance_menu(index)
    }

    /// A right click on the chat panel: the menu of the agent whose code
    /// or avatar is under the pointer, else, on the bar over the chat,
    /// of the agent the bar names. Returns whether a menu opened; when
    /// none did, the chat's text menu may.
    pub(in crate::app) fn open_chat_agent_menu(&mut self, column: u16, row: u16) -> bool {
        let linked = (self.link_at(column, row))
            .or_else(|| self.avatar_link_at(column, row))
            .and_then(|hit| crate::app::agent_links::agent_link_id(&hit.url))
            .map(str::to_string);
        if let Some(id) = linked {
            return self.open_agent_menu(&id, column, row);
        }
        let on_bar = contains(self.areas.chat, column, row) && self.on_chat_bar(row);
        on_bar && self.open_chat_bar_menu(column, row)
    }

    /// The menu of the agent whose chat the bar over the chat heads, at
    /// a screen cell, as a right click on that bar opens it. Returns
    /// whether a menu opened. The desktop draws the bar itself and sends
    /// its right presses here.
    pub fn open_chat_bar_menu(&mut self, column: u16, row: u16) -> bool {
        match self.chat_bar_agent() {
            Some(id) => self.open_agent_menu(&id, column, row),
            None => false,
        }
    }

    /// Whether screen row `row` is the chat panel's header bar.
    fn on_chat_bar(&self, row: u16) -> bool {
        (self.areas.chat_tabs).is_some_and(|bar| row >= bar.y && row < bar.bottom())
            || self.areas.chat.is_some_and(|chat| row == chat.y)
    }

    /// The agent whose chat the bar heads: a member's in its channel, or
    /// the agent on screen in an app that shows its tabs. None under a
    /// view over the chat, or over a channel's own chat, which is the
    /// channel's rather than its coordinator's.
    fn chat_bar_agent(&self) -> Option<String> {
        if self.detail.view.is_some() {
            return None;
        }
        if let Some(member) = self.member_chat() {
            return Some(member.id.clone());
        }
        let shown = !self.active_agent_id.is_empty()
            && !self.channel_app()
            && self.has_agent_tabs(self.agents_tab);
        shown.then(|| self.active_agent_id.clone())
    }
}
