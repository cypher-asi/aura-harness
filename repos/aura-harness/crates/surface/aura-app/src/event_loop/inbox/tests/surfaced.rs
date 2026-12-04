//! A member's finished assignment surfaced in its channel: its result
//! posted under its name and quoted to its coordinator, once; replies to
//! plain requests stay between the agents.

use super::super::answers::answer_seen;
use super::super::peers::circle_of;
use super::super::*;
use super::support::{code_of, new_channel, start, take_all};
use crate::event_loop::channels::create_channel;
use crate::event_loop::channels::surface::post::flush;
use crate::event_loop::subagents::tests::fixture;
use aura_store_db::{ChannelPost, PostAuthor};

const REPORT: &str = "Built the footer. All links work. Tests pass.\n\n## Details\n- a.rs";
const POSTED: &str = "Built the footer. All links work.";

/// The conversation of an agent that saw `prompt` and said `said`.
fn conversation(prompt: &str, said: &str) -> Vec<Message> {
    vec![Message::user(prompt), Message::assistant(said)]
}

fn posts(hub: &AgentHub, channel_id: &str) -> Vec<ChannelPost> {
    hub.channels
        .as_ref()
        .unwrap()
        .posts(channel_id, None)
        .unwrap()
}

#[tokio::test]
async fn a_finished_assignment_posts_its_result_and_quotes_it_once() {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let member = start(&mut fixture, channel.coordinator, "reviewer").await;
    let [assigned] = take_all(&mut notices).try_into().unwrap();
    let hub = &fixture.hub;

    answer_seen(hub, member, &conversation(&assigned.prompt, REPORT));
    let [reply] = take_all(&mut notices).try_into().unwrap();
    assert_eq!(reply.to, channel.coordinator);
    let code = code_of(&fixture, member);
    assert!(
        reply.prompt.contains(&format!(
            "\n\nPosted in the channel under {code}: \"{POSTED}\" Don't repeat it there.\n\n{REPORT}"
        )),
        "{}",
        reply.prompt
    );
    flush(hub).await;
    let stored = posts(hub, &channel.id);
    let [post] = stored.as_slice() else {
        panic!("one post: {stored:?}")
    };
    assert_eq!(post.author, PostAuthor::Agent(member));
    assert_eq!(post.text, POSTED);

    // The same news again, for a second assignment, isn't posted twice.
    let again = super::support::to_member(&code, "Check the footer once more.");
    assign(hub, channel.coordinator, again).await.unwrap();
    let [assigned] = take_all(&mut notices).try_into().unwrap();
    answer_seen(hub, member, &conversation(&assigned.prompt, REPORT));
    let [reply] = take_all(&mut notices).try_into().unwrap();
    assert!(
        !reply.prompt.contains("Posted in the channel"),
        "{}",
        reply.prompt
    );
    flush(hub).await;
    assert_eq!(posts(hub, &channel.id).len(), 1);
}

#[tokio::test]
async fn a_reply_to_a_plain_request_is_not_posted() {
    let mut fixture = fixture("unused");
    let mut notices = fixture.hub.take_notices();
    let channel = create_channel(&fixture.hub, new_channel("site", None))
        .await
        .unwrap();
    let first = start(&mut fixture, channel.coordinator, "reviewer").await;
    let second = start(&mut fixture, channel.coordinator, "tests").await;
    take_all(&mut notices);
    let hub = &fixture.hub;
    let circle = circle_of(hub, first).unwrap();
    let peer = circle.find(&second.to_hex()).unwrap().clone();
    let question = "Which parser do the tests use?";
    send(
        hub,
        &circle,
        InboxKind::Request,
        &peer,
        Some("Parser"),
        question,
        None,
    )
    .unwrap();
    let [asked] = take_all(&mut notices).try_into().unwrap();

    answer_seen(
        hub,
        second,
        &conversation(&asked.prompt, "The LR one, in src/parse.rs."),
    );
    let [reply] = take_all(&mut notices).try_into().unwrap();
    assert_eq!(reply.to, first);
    assert!(
        !reply.prompt.contains("Posted in the channel"),
        "{}",
        reply.prompt
    );
    flush(hub).await;
    assert!(posts(hub, &channel.id).is_empty());
}
