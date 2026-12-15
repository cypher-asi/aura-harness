//! Channels and the mail agents send each other.

use crate::app::{App, NotificationType};
use crate::events::{ChannelCommand, UiCommand};

impl App {
    /// Apply a command about channels or mail; any other comes back.
    pub(super) fn channel_ui_command(&mut self, cmd: UiCommand) -> Option<UiCommand> {
        match cmd {
            UiCommand::SetChannels(channels) => self.set_channels(channels),
            UiCommand::Channel(command) => self.channel_command(command),
            UiCommand::AddMail(mail) => self.add_mail(mail),
            UiCommand::SetThreadSubject { thread_id, subject } => {
                self.set_thread_subject(thread_id, &subject);
            }
            other => return Some(other),
        }
        None
    }

    /// Apply a command for one channel's tabs.
    fn channel_command(&mut self, command: ChannelCommand) {
        match command {
            ChannelCommand::CheckoutProbed {
                generation,
                folder,
                root,
            } => {
                if let Some(form) = self.channel_form_mut() {
                    form.checkout_probed(generation, folder, root);
                }
            }
            ChannelCommand::Post { channel_id, post } => self.add_channel_post(channel_id, post),
            ChannelCommand::SetPosts { channel_id, posts } => {
                self.set_channel_posts(channel_id, posts);
            }
            ChannelCommand::SetPostSummaries {
                channel_id,
                summaries,
            } => self.set_post_summaries(channel_id, summaries),
            ChannelCommand::QueuePage { request, url } => {
                self.open_resolved_queue_page(&request, url.as_deref());
            }
            ChannelCommand::SetMergeQueue { channel_id, queue } => {
                self.set_merge_queue(channel_id, queue);
            }
            ChannelCommand::MergeLive {
                channel_id,
                entry_id,
                update,
            } => self.merge_live(&channel_id, &entry_id, update),
            ChannelCommand::MergeRunnerOutput {
                channel_id,
                entry_id,
                output,
            } => self.merge_runner_output(channel_id, &entry_id, output),
            ChannelCommand::PlanReviews {
                channel_id,
                reviews,
            } => self.set_plan_reviews(channel_id, reviews),
            ChannelCommand::Moved { text, at_ms, to } => self.mark_moved(&text, at_ms, to),
            ChannelCommand::SlugRefused {
                channel_id,
                slug,
                reason,
            } => self.channel_slug_refused(&channel_id, slug, reason),
            ChannelCommand::RepoNotice(notice) => {
                self.show_repo_notice(notice);
            }
            ChannelCommand::RepoSetups(setups) => self.set_channel_setups(setups),
        }
    }
    fn show_repo_notice(&mut self, notice: Result<String, String>) {
        self.notifications.show(Some(match notice {
            Ok(text) => (text, NotificationType::Success),
            Err(text) => (text, NotificationType::Warning),
        }));
    }

    /// A late lookup or unsolicited reply cannot launch a browser.
    fn open_resolved_queue_page(&mut self, request: &str, url: Option<&str>) {
        if self.pending.queue_page.as_deref() != Some(request) {
            return;
        }
        self.pending.queue_page = None;
        if let Some(url) = url.filter(|url| url.starts_with("https://github.com/")) {
            self.open_link(url);
        } else {
            self.queue_page_unavailable();
        }
    }
}
