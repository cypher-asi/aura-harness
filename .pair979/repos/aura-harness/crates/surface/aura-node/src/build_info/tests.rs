use super::*;

#[test]
fn only_7_to_40_hex_digits_count_as_a_commit() {
    let cases = [
        ("0cc721d3a1e4", Some("0cc721d3a1e4")),
        (" 0cc721d3a1e4\n", Some("0cc721d3a1e4")),
        ("0cc721d", Some("0cc721d")),
        ("0cc721", None),
        (
            "a1e413fe0cc721d3a1e413fe0cc721d3a1e413fe",
            Some("a1e413fe0cc721d3a1e413fe0cc721d3a1e413fe"),
        ),
        ("a1e413fe0cc721d3a1e413fe0cc721d3a1e413fe0", None),
        ("", None),
        ("not-a-sha", None),
        ("0cc721d3 a1e4", None),
        ("ghp_0123456789", None),
    ];
    for (input, expected) in cases {
        assert_eq!(valid_sha(input), expected, "{input:?}");
    }
}

#[test]
fn the_boot_time_is_the_btime_line_of_proc_stat() {
    let stat = "cpu  1 2 3 4\nintr 5\nctxt 6\nbtime 1796366160\nprocesses 7\n";
    let cases = [
        (stat, Some(1_796_366_160)),
        ("cpu 1\nbtime  1796366160 \n", Some(1_796_366_160)),
        ("cpu 1\nprocesses 7\n", None),
        ("btime 0\n", None),
        ("btime soon\n", None),
        ("", None),
    ];
    for (input, expected) in cases {
        assert_eq!(parse_btime(input), expected, "{input:?}");
    }
}

#[test]
fn the_start_is_recorded_once_and_uptime_counts_from_it() {
    mark_started();
    let first = uptime();
    let second = uptime();
    assert_eq!(first.started_at, second.started_at);
    assert!(second.uptime_secs >= first.uptime_secs);
    assert!(DateTime::parse_from_rfc3339(&first.started_at).is_ok());
    if let Some(booted) = &first.machine_booted_at {
        let booted = DateTime::parse_from_rfc3339(booted).unwrap_or_else(|e| panic!("{e}"));
        let started =
            DateTime::parse_from_rfc3339(&first.started_at).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            booted <= started,
            "the machine booted before the node started"
        );
    }
    if cfg!(target_os = "linux") {
        assert!(first.machine_booted_at.is_some(), "Linux has /proc/stat");
    }
}
