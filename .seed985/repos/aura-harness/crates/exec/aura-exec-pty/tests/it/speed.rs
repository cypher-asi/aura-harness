//! How fast the terminal is: a key's echo coming back, and heavy output
//! parsed. The numbers are printed (`--nocapture`) for the record; the
//! bounds only catch a terminal gone badly slow, as debug builds on a
//! busy machine are much slower than a release build.

#![cfg(unix)]

use super::session::{start, wait_for};
use aura_exec_pty::{Emulator, Size};
use std::time::{Duration, Instant};

#[test]
fn heavy_output_is_parsed_quickly() {
    let output = "y\r\n".repeat(200_000);
    let mut emulator = Emulator::new(Size::new(120, 40), 10_000);
    let started = Instant::now();
    for chunk in output.as_bytes().chunks(64 * 1024) {
        emulator.feed(chunk);
    }
    let took = started.elapsed();
    let mb_per_s = f64::from(u32::try_from(output.len()).unwrap()) / took.as_secs_f64() / 1e6;
    eprintln!(
        "emulator: 200000 lines ({} bytes) in {took:?}, {mb_per_s:.1} MB/s",
        output.len()
    );
    assert!(took < Duration::from_secs(10), "{took:?}");
}

#[test]
fn a_big_file_of_long_colored_lines_is_parsed_quickly() {
    let line = format!(
        "\x1b[32m{}\x1b[0m {}\r\n",
        "src/main.rs:42:",
        "x".repeat(100)
    );
    let output = line.repeat(20_000);
    let mut emulator = Emulator::new(Size::new(120, 40), 10_000);
    let started = Instant::now();
    for chunk in output.as_bytes().chunks(64 * 1024) {
        emulator.feed(chunk);
    }
    let took = started.elapsed();
    let mb_per_s = f64::from(u32::try_from(output.len()).unwrap()) / took.as_secs_f64() / 1e6;
    eprintln!(
        "emulator: 20000 colored 120-column lines ({} bytes) in {took:?}, {mb_per_s:.1} MB/s",
        output.len()
    );
    assert!(took < Duration::from_secs(10), "{took:?}");
}

#[test]
fn a_key_echoes_back_at_once() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(80, 10));
    wait_for(&session, &notes, |shot| shot.text().ends_with('$'));
    let mut times = Vec::new();
    for typed in 1..=20 {
        let started = Instant::now();
        session.write(b"x").expect("typed");
        let want = format!("$ {}", "x".repeat(typed));
        wait_for(&session, &notes, |shot| shot.text().ends_with(&want));
        times.push(started.elapsed());
    }
    times.sort();
    let median = times[times.len() / 2];
    eprintln!(
        "key to echo: min {:?}, median {median:?}, max {:?}",
        times[0],
        times[times.len() - 1]
    );
    assert!(median < Duration::from_millis(250), "{median:?}");
}

#[test]
fn a_flood_of_output_finishes_and_the_prompt_comes_back() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(80, 24));
    wait_for(&session, &notes, |shot| shot.text().ends_with('$'));
    let started = Instant::now();
    session
        .write(b"yes | head -n 200000; echo done\r")
        .expect("typed");
    wait_for(&session, &notes, |shot| shot.text().ends_with("done\n$"));
    let took = started.elapsed();
    eprintln!("yes | head -n 200000 to the prompt: {took:?}");
    assert!(took < Duration::from_secs(30), "{took:?}");
}

/// A frame copying the screen out never waits long behind the parser,
/// however much a program prints: the parser hands the screen over to a
/// draw waiting for it between small pieces of output.
#[test]
fn a_draw_never_waits_long_behind_a_flood() {
    let dir = tempfile::tempdir().expect("dir");
    let (session, notes) = start("/bin/sh", dir.path(), Size::new(120, 40));
    wait_for(&session, &notes, |shot| shot.text().ends_with('$'));
    session
        .write(b"yes | head -n 1000000; echo done\r")
        .expect("typed");
    let mut shot = aura_exec_pty::Snapshot::default();
    let mut waits = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    while !shot.text().ends_with("done\n$") {
        assert!(Instant::now() < deadline, "never finished");
        let started = Instant::now();
        session.render(&mut shot);
        waits.push(started.elapsed());
        std::thread::sleep(Duration::from_millis(2));
    }
    waits.sort();
    let longest = waits[waits.len() - 1];
    eprintln!(
        "a draw during 1000000 lines: median {:?}, p99 {:?}, longest {longest:?} over {} draws",
        waits[waits.len() / 2],
        waits[waits.len() * 99 / 100],
        waits.len()
    );
    assert!(longest < Duration::from_millis(250), "{longest:?}");
}
