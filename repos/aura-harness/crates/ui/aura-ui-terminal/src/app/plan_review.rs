//! Plans waiting for the user's review in a channel (`/plan <request>` in
//! its coordinator's chat), as the hub last sent them
//! ([`ChannelCommand::PlanReviews`](crate::events::ChannelCommand)).

use super::App;
use crate::events::PlanReviewView;
use std::collections::HashMap;

/// Each channel's plans waiting for review, newest first, by channel id.
#[derive(Debug, Default)]
pub(crate) struct PlanReviews {
    by_channel: HashMap<String, Vec<PlanReviewView>>,
}

impl App {
    /// Keep `reviews`, every plan waiting for review in channel
    /// `channel_id`; none forgets the channel's.
    pub(in crate::app) fn set_plan_reviews(
        &mut self,
        channel_id: String,
        mut reviews: Vec<PlanReviewView>,
    ) {
        reviews.sort_by_key(|review| std::cmp::Reverse(review.at_ms));
        if reviews.is_empty() {
            self.plan_reviews.by_channel.remove(&channel_id);
        } else {
            self.plan_reviews.by_channel.insert(channel_id, reviews);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{ChannelCommand, UiCommand};

    fn review(member: &str, at_ms: u64) -> PlanReviewView {
        PlanReviewView {
            member: member.to_string(),
            code: member.to_uppercase(),
            at_ms,
            ..PlanReviewView::default()
        }
    }

    #[test]
    fn reviews_are_kept_by_channel_newest_first_and_cleared_by_none() {
        let mut app = App::new();
        app.process_command(UiCommand::Channel(ChannelCommand::PlanReviews {
            channel_id: "c1".to_string(),
            reviews: vec![review("a", 1), review("b", 2)],
        }));
        let kept = &app.plan_reviews.by_channel["c1"];
        assert_eq!(kept[0].member, "b");
        assert_eq!(kept[1].member, "a");
        app.process_command(UiCommand::Channel(ChannelCommand::PlanReviews {
            channel_id: "c1".to_string(),
            reviews: Vec::new(),
        }));
        assert!(app.plan_reviews.by_channel.is_empty());
    }
}
