//! One line per run, for comparing builds: what ran and what it measured,
//! tab-separated, appended to the file `AURA_LOAD_SUMMARY` names
//! (`scripts/load-runs.sh` sets it). Many runs' lines are compared build
//! by build, by the median and range of each number.

use super::measure::Spread;
use super::Measured;
use std::fmt::Write as _;
use std::io::Write as _;
use std::time::Duration;

/// The names of a summary line's fields, in order. Times are in ms, the
/// loop's busy share and the frames the UI ended on an efficiency core in
/// percent, the counts over a limit per 1,000 and memory in MiB.
/// `scripts/load-runs.sh` writes the same names.
pub(super) const FIELDS: [&str; 22] = [
    "build",
    "agents",
    "content",
    "burn",
    "nice",
    "secs",
    "probe_p50",
    "probe_p99",
    "probe_max",
    "loop_busy",
    "frames",
    "frame_p99",
    "frame_max",
    "key_p50",
    "key_p99",
    "key_max",
    "stall",
    "frames_over_8ms",
    "frames_over_16ms",
    "keys_over_16ms",
    "rss_mib",
    "ui_ecore_pct",
];

/// The fields a lower number is better in, which a comparison judges.
const JUDGED: [&str; 14] = [
    "probe_p50",
    "probe_p99",
    "probe_max",
    "loop_busy",
    "frame_p99",
    "frame_max",
    "key_p50",
    "key_p99",
    "key_max",
    "stall",
    "frames_over_8ms",
    "frames_over_16ms",
    "keys_over_16ms",
    "rss_mib",
];

fn ms(took: Duration) -> String {
    format!("{:.2}", took.as_secs_f64() * 1000.0)
}

/// `measured` as one line of [`FIELDS`], for the build named `build`.
pub(super) fn line(build: &str, measured: &Measured) -> String {
    let waits = Spread::of(&measured.waits);
    let frames = Spread::of(&measured.ui.frames);
    let keys = Spread::of(&measured.ui.keys);
    let busy: Duration = measured.loop_events.0.values().flatten().sum();
    let per_mille = |samples: &[Duration], limit_ms: u64| {
        let share = Spread::per_mille_over(samples, Duration::from_millis(limit_ms));
        format!("{share:.1}")
    };
    let fields = [
        build.replace(['\t', '\n'], " "),
        measured.n.to_string(),
        measured.content.describe(),
        measured.burn.to_string(),
        crate::priority::runtime_nice().to_string(),
        measured.span.as_secs().to_string(),
        ms(waits.p50),
        ms(waits.p99),
        ms(waits.max),
        format!(
            "{:.1}",
            100.0 * busy.as_secs_f64() / measured.span.as_secs_f64()
        ),
        frames.count.to_string(),
        ms(frames.p99),
        ms(frames.max),
        ms(keys.p50),
        ms(keys.p99),
        ms(keys.max),
        ms(measured.ui.longest_gap),
        per_mille(&measured.ui.frames, 8),
        per_mille(&measured.ui.frames, 16),
        per_mille(&measured.ui.keys, 16),
        measured
            .rss
            .1
            .map_or_else(|| "-".to_string(), |mib| format!("{mib:.0}")),
        if measured.ui.log.frames == 0 {
            "-".to_string()
        } else {
            format!("{:.0}", measured.ui.log.efficiency_share())
        },
    ];
    fields.join("\t")
}

/// Add `measured`'s line to the file `AURA_LOAD_SUMMARY` names, if it
/// names one, labelled with `AURA_LOAD_BUILD`; a new file starts with
/// the names of the fields.
pub(super) fn append(measured: &Measured) {
    let Some(path) = std::env::var_os("AURA_LOAD_SUMMARY") else {
        return;
    };
    let build = std::env::var("AURA_LOAD_BUILD").unwrap_or_else(|_| "-".to_string());
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    if file.metadata().unwrap().len() == 0 {
        writeln!(file, "{}", FIELDS.join("\t")).unwrap();
    }
    writeln!(file, "{}", line(&build, measured)).unwrap();
}

/// The median of `values`: the middle one, or halfway between the middle
/// two.
pub(super) fn median(values: &[f64]) -> Option<f64> {
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    match sorted.len() {
        0 => None,
        len if len % 2 == 1 => Some(sorted[mid]),
        _ => Some(f64::midpoint(sorted[mid - 1], sorted[mid])),
    }
}

/// The lowest and the highest of `values`.
pub(super) fn range(values: &[f64]) -> Option<(f64, f64)> {
    let low = values.iter().copied().reduce(f64::min)?;
    let high = values.iter().copied().reduce(f64::max)?;
    Some((low, high))
}

/// How one build compares with another in a number a lower value is
/// better in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Verdict {
    Better,
    Worse,
    /// Within the runs' spread, or the pairs disagree
    Same,
    /// Fewer than three runs of each
    TooFew,
}

/// Fewer pairs than this give no verdict.
const LEAST_PAIRS: usize = 3;

/// How `after` compares with `before`, run by run in the same rounds: a
/// change counts when its median is better by more than half the larger
/// of the two builds' ranges, and at least four in five of the pairs (the
/// two builds' runs in one round) agree.
pub(super) fn verdict(before: &[f64], after: &[f64]) -> Verdict {
    let pairs = before.len().min(after.len());
    let (Some(old), Some(new), Some(old_range), Some(new_range)) =
        (median(before), median(after), range(before), range(after))
    else {
        return Verdict::TooFew;
    };
    if pairs < LEAST_PAIRS {
        return Verdict::TooFew;
    }
    let spread = (old_range.1 - old_range.0).max(new_range.1 - new_range.0);
    if (new - old).abs() <= spread / 2.0 {
        return Verdict::Same;
    }
    let lower = new < old;
    let agreeing = (before.iter().zip(after))
        .filter(|(old, new)| if lower { new < old } else { new > old })
        .count();
    // At least four in five, rounded up.
    if agreeing * 5 < pairs * 4 {
        return Verdict::Same;
    }
    if lower {
        Verdict::Better
    } else {
        Verdict::Worse
    }
}

/// The runs in `text`, a header of field names and a line per run, as
/// columns: each field's values by build, builds in the order they first
/// appear.
struct Runs<'a> {
    fields: Vec<&'a str>,
    builds: Vec<&'a str>,
    /// For each build, its runs' values, field by field
    values: Vec<Vec<Vec<&'a str>>>,
}

impl<'a> Runs<'a> {
    fn read(text: &'a str) -> Self {
        let mut lines = text.lines().filter(|line| !line.trim().is_empty());
        let fields: Vec<&str> = lines.next().unwrap_or_default().split('\t').collect();
        let mut runs = Self {
            fields,
            builds: Vec::new(),
            values: Vec::new(),
        };
        for line in lines {
            let cells: Vec<&str> = line.split('\t').collect();
            let build = cells.first().copied().unwrap_or("-");
            let at = (runs.builds.iter().position(|known| *known == build)).unwrap_or_else(|| {
                runs.builds.push(build);
                runs.values.push(vec![Vec::new(); runs.fields.len()]);
                runs.builds.len() - 1
            });
            for (field, cell) in cells.iter().enumerate().take(runs.fields.len()) {
                runs.values[at][field].push(cell);
            }
        }
        runs
    }

    /// The numbers of `build`'s `field`, unless one of them isn't a
    /// number; a `-` is no value.
    fn numbers(&self, build: usize, field: usize) -> Option<Vec<f64>> {
        (self.values[build][field].iter())
            .filter(|cell| **cell != "-" && !cell.is_empty())
            .map(|cell| cell.parse().ok())
            .collect()
    }
}

/// One build's `values` of a field as a cell: the median and range of
/// numbers, or the distinct words.
fn cell(numbers: Option<&[f64]>, words: &[&str]) -> String {
    match numbers {
        Some(numbers) if !numbers.is_empty() => {
            let (low, high) = range(numbers).unwrap_or_default();
            let mid = median(numbers).unwrap_or_default();
            format!("{mid:.2} ({low:.2}-{high:.2})")
        }
        Some(_) => "-".to_string(),
        None => {
            let mut distinct: Vec<&str> = Vec::new();
            for word in words {
                if !distinct.contains(word) {
                    distinct.push(word);
                }
            }
            distinct.join(",")
        }
    }
}

/// The runs in `text` compared: a row per field, a column per build
/// giving the median and range of its runs, and for each build after the
/// first, in the fields a lower number is better in, how it compares with
/// the first.
pub(super) fn compare(text: &str) -> String {
    let runs = Runs::read(text);
    let mut out = String::new();
    let _ = write!(out, "{:<18}", "");
    for build in &runs.builds {
        let _ = write!(out, " {build:<30}");
    }
    let _ = writeln!(out);
    let _ = write!(out, "{:<18}", "runs");
    for build in 0..runs.builds.len() {
        let _ = write!(out, " {:<30}", runs.values[build][0].len());
    }
    let _ = writeln!(out);
    for (field, name) in runs.fields.iter().enumerate().skip(1) {
        let _ = write!(out, "{name:<18}");
        let first = runs.numbers(0, field);
        for build in 0..runs.builds.len() {
            let numbers = runs.numbers(build, field);
            let mut text = cell(numbers.as_deref(), &runs.values[build][field]);
            if let (true, Some(before), Some(after)) = (build > 0, &first, &numbers) {
                if JUDGED.contains(name) {
                    let _ = write!(text, " {:?}", verdict(before, after));
                }
            }
            let _ = write!(out, " {text:<30}");
        }
        let _ = writeln!(out);
    }
    out
}

#[test]
#[ignore = "compares runs: scripts/load-runs.sh runs it with AURA_LOAD_RUNS"]
fn the_runs_compared() {
    let path = std::env::var("AURA_LOAD_RUNS").expect("AURA_LOAD_RUNS names the runs' file");
    // On a line of its own, after the test's name.
    print!("\n{}", compare(&std::fs::read_to_string(path).unwrap()));
}

#[test]
fn a_summary_line_has_every_field_in_order() {
    let ms = Duration::from_millis;
    let mut frames = vec![ms(4); 998];
    frames.extend([ms(9), ms(20)]);
    let measured = Measured {
        n: 200,
        content: super::Content {
            code: true,
            mail: true,
            ..super::Content::default()
        },
        burn: 16,
        loop_events: super::measure::ByKind::default(),
        waits: vec![ms(1), ms(2), ms(3)],
        ui: super::screen::UiStats {
            frames,
            keys: vec![ms(5), ms(17)],
            longest_gap: ms(30),
            ..super::screen::UiStats::default()
        },
        dropped: 0,
        rss: (Some(100.0), Some(370.4)),
        native: aura_store_db::NativeMemory::default(),
        span: Duration::from_secs(10),
    };
    let line = line("main\t+x", &measured);
    let cells: Vec<&str> = line.split('\t').collect();
    assert_eq!(cells.len(), FIELDS.len());
    let field = |name: &str| cells[FIELDS.iter().position(|known| *known == name).unwrap()];
    assert_eq!(field("build"), "main +x", "a tab in a label is a space");
    assert_eq!(field("content"), "code,mail");
    assert_eq!(field("probe_p50"), "2.00");
    assert_eq!(field("frames"), "1000");
    assert_eq!(field("frame_max"), "20.00");
    assert_eq!(field("frames_over_8ms"), "2.0");
    assert_eq!(field("frames_over_16ms"), "1.0");
    assert_eq!(field("keys_over_16ms"), "500.0");
    assert_eq!(field("stall"), "30.00");
    assert_eq!(field("rss_mib"), "370");
    assert!(field("nice").parse::<i32>().is_ok());
}

#[test]
fn the_runner_writes_the_same_fields() {
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../scripts/load-runs.sh");
    let script = std::fs::read_to_string(script).unwrap();
    let listed = (script.lines())
        .find_map(|line| line.strip_prefix("fields=("))
        .and_then(|rest| rest.strip_suffix(')'))
        .expect("the script lists the fields");
    assert_eq!(listed.split(' ').collect::<Vec<_>>(), FIELDS);
}

#[test]
fn the_median_and_range_of_runs() {
    assert_eq!(median(&[]), None);
    assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
    assert_eq!(median(&[4.0, 1.0, 3.0, 2.0]), Some(2.5));
    assert_eq!(range(&[3.0, 1.0, 2.0]), Some((1.0, 3.0)));
    assert_eq!(range(&[]), None);
}

#[test]
fn a_change_counts_beyond_the_spread_when_the_pairs_agree() {
    let before = [10.0, 11.0, 12.0, 10.5, 11.5];
    assert_eq!(
        verdict(&before, &[5.0, 5.5, 6.0, 5.2, 5.8]),
        Verdict::Better
    );
    assert_eq!(
        verdict(&before, &[20.0, 21.0, 22.0, 20.5, 21.5]),
        Verdict::Worse
    );
    // Within half the larger range
    assert_eq!(
        verdict(&before, &[10.0, 10.5, 11.5, 10.2, 11.0]),
        Verdict::Same
    );
    // Lower beyond the spread, but two of five rounds the other way
    let uneven = [10.0, 10.0, 10.0, 10.0, 13.0];
    assert_eq!(
        verdict(&uneven, &[5.0, 5.0, 5.0, 11.0, 11.0]),
        Verdict::Better
    );
    assert_eq!(
        verdict(&uneven, &[5.0, 5.0, 5.0, 11.0, 14.0]),
        Verdict::Same
    );
    assert_eq!(verdict(&[1.0, 2.0], &[0.1, 0.2]), Verdict::TooFew);
}

#[test]
fn runs_are_compared_build_by_build() {
    let text = "build\tcontent\tkey_p99\tframes\n\
                main\tall\t10\t600\n.\tall\t5\t610\n\
                main\tall\t11\t-\n.\tall\t5.5\t620\n\
                main\tall\t12\t590\n.\tall\t6\t615\n";
    let out = compare(text);
    let row = |name: &str| {
        (out.lines())
            .find(|line| line.starts_with(name))
            .unwrap()
            .to_string()
    };
    assert!(row("runs").contains('3'), "{out}");
    assert!(row("key_p99").contains("11.00 (10.00-12.00)"), "{out}");
    assert!(row("key_p99").contains("5.50 (5.00-6.00) Better"), "{out}");
    assert!(row("frames").contains("595.00 (590.00-600.00)"), "{out}");
    assert!(!row("frames").contains("Better"), "frames aren't judged");
    assert!(row("content").contains("all"), "{out}");
}
