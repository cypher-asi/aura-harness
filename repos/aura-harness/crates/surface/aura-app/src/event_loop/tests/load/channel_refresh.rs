//! Compare a channel-only refresh to the full lists it used to build.
//! Run `channel_refresh_pairs` alone with `--ignored --nocapture`. Use
//! `--features dhat-heap` separately for allocated bytes, not timings.
use super::*;

#[tokio::test]
async fn member_rows_follow_the_full_lists_across_changes() {
    let (fixture, _commands) = fixture();
    let hub = &fixture.hub;
    assert!(hub.member_rows().is_empty());
    let cast = cast(&fixture, 4).await;
    let member = cast.local[0].0;
    let before = hub.member_rows();
    assert_eq!(before, hub.full_list_members());
    {
        let mut registry = subagents::lock(&hub.registry);
        registry.set_title(member, "Changed").unwrap();
        registry.archive(cast.cloud[0]).unwrap();
    }
    let after = hub.member_rows();
    assert_eq!(after, hub.full_list_members());
    assert_ne!(before[&member], after[&member]);
    assert!(after[&cast.cloud[0]].archived_at_ms.is_some());
}

#[test]
#[ignore = "load measurement"]
fn channel_refresh_pairs() {
    let runtime = app_runtime();
    for count in env_list("AURA_LOAD_CHANNELS", &[4, 20]) {
        for busy in [false, true] {
            runtime.block_on(compare(count, busy));
        }
    }
}

async fn compare(count: usize, busy: bool) {
    let (fixture, mut commands) = fixture();
    let drain = tokio::spawn(async move { while commands.recv().await.is_some() {} });
    let mut casts = Vec::new();
    for i in 0..count {
        casts.push(cast::named_cast(&fixture, 8, &format!("load-{i}")).await);
    }
    let hub = &fixture.hub;
    pace(hub);
    assert_eq!(hub.member_rows(), hub.full_list_members());
    let (events, rx) = mpsc::channel(100);
    let mut b = borrowed(&fixture);
    let quit = CancellationToken::new();
    let mut inbox = loop_inbox(&fixture, &mut b, rx, &quit);
    let mut state = loop_state(&fixture, &mut b);
    owed::restore_saved(&mut state).await;
    let stop = Arc::new(AtomicBool::new(false));
    let mut started = startup::Startup::finished();
    let mut drivers = Vec::new();
    if busy {
        for cast in casts {
            start_streams(&state, &cast.cloud, &stop, Content::default()).await;
            let driver = Driver {
                hub: Arc::clone(hub),
                cast,
                stop: Arc::clone(&stop),
            };
            drivers.push(tokio::spawn(driver.run()));
        }
    }
    let workload = async {
        tokio::time::sleep(WARM_UP).await;
        println!("{count} channels busy={busy}");
        pairs(hub, &events).await;
        stop.store(true, Ordering::Relaxed);
        quit.cancel();
    };
    tokio::join!(
        run::run_loop(&mut state, &mut inbox, &mut started),
        workload
    );
    for driver in drivers {
        driver.abort();
    }
    hub.cancel_all();
    drain.abort();
}

#[derive(Default)]
struct Refresh {
    cpu: Duration,
    allocated: u64,
    waits: Vec<Duration>,
}

// Both futures are polled on the same thread by join!: the probe queues
// immediately before the synchronous refresh and is taken by the real loop
// once that work gives the thread back. Alternate first position per pair.
async fn pairs(hub: &AgentHub, events: &mpsc::Sender<UiEvent>) {
    #[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
    let _profiler = dhat::Profiler::builder().testing().build();
    let rounds = if cfg!(feature = "dhat-heap") { 3 } else { 200 };
    let mut samples = [Refresh::default(), Refresh::default()];
    let timings = &hub.loop_work.timings;
    timings.enable();
    timings.take();
    let mut order = Vec::new();
    for round in 0..rounds {
        for index in [round % 2, 1 - round % 2] {
            tokio::time::sleep(Duration::from_millis(5)).await;
            order.push(index);
            let before = cpus::ThreadClock::now().unwrap_or_default();
            timings.probe_sent();
            events.try_send(UiEvent::ShowHelp).unwrap();
            let bytes = allocated();
            let rows = if index == 0 {
                hub.full_list_members()
            } else {
                hub.member_rows()
            };
            assert!(!rows.is_empty());
            samples[index].allocated += allocated() - bytes;
            samples[index].cpu += cpus::ThreadClock::now()
                .unwrap_or_default()
                .since(before)
                .ran;
        }
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let waits = timings.take().waits;
    assert_eq!(waits.len(), order.len());
    for (index, wait) in order.into_iter().zip(waits) {
        samples[index].waits.push(wait);
    }
    for (label, sample) in ["full", "members"].into_iter().zip(samples) {
        let spread = Spread::of(&sample.waits);
        println!(
            "{label}: CPU {:?} allocated {} probe {spread:?}",
            sample.cpu, sample.allocated
        );
    }
}

fn allocated() -> u64 {
    #[cfg(all(feature = "dhat-heap", not(feature = "load-mimalloc")))]
    return dhat::HeapStats::get().total_bytes;
    #[cfg(not(all(feature = "dhat-heap", not(feature = "load-mimalloc"))))]
    0
}
