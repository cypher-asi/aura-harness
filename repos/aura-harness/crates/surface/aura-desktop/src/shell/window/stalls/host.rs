//! Linux counters only. No process enumeration and no attribution of host
//! usage to Aura's children. Missing or reset counters stay unknown.
#[derive(Default, Debug, Clone, Copy)]
pub(super) struct Host {
    pub cpu_pct: Option<u64>,
    pub available_pct: Option<u64>,
    pub swap_in_pages: Option<u64>,
    pub io_stall_us: Option<u64>,
    pub desktop_cpu_ticks: Option<u64>,
    pub desktop_rss_kib: Option<u64>,
    pub desktop_read_bytes: Option<u64>,
    pub desktop_write_bytes: Option<u64>,
}

#[derive(Default)]
pub(super) struct Sampler {
    cpu: Option<(u64, u64)>,
    swap: Option<u64>,
    io: Option<u64>,
    process: Option<u64>,
    read: Option<u64>,
    written: Option<u64>,
}

fn counter(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        line.strip_prefix(key)?
            .split_whitespace()
            .next()?
            .parse()
            .ok()
    })
}

fn delta(previous: &mut Option<u64>, next: Option<u64>) -> Option<u64> {
    let old = std::mem::replace(previous, next);
    next?.checked_sub(old?)
}

fn cpu(text: &str) -> Option<(u64, u64)> {
    let mut fields = text
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace();
    let mut total = 0u64;
    let mut idle = 0;
    for i in 0..8 {
        let v = fields.next()?.parse::<u64>().ok()?;
        total = total.checked_add(v)?;
        if matches!(i, 3 | 4) {
            idle += v;
        }
    }
    Some((total, total - idle))
}

fn usage(old: Option<(u64, u64)>, next: Option<(u64, u64)>) -> Option<u64> {
    let (total, busy) = next?;
    let (then, used) = old?;
    busy.checked_sub(used)?
        .checked_mul(100)?
        .checked_div(total.checked_sub(then)?)
        .filter(|v| *v <= 100)
}

fn read(path: &str) -> String {
    use std::io::Read;
    let mut text = String::new();
    if let Ok(file) = std::fs::File::open(path) {
        if file.take(32768).read_to_string(&mut text).is_err() {
            text.clear();
        }
    }
    text
}

impl Sampler {
    pub fn sample(&mut self) -> Host {
        if !cfg!(target_os = "linux") {
            return Host::default();
        }
        let mem = read("/proc/meminfo");
        let next = cpu(&read("/proc/stat"));
        let previous = std::mem::replace(&mut self.cpu, next);
        let io = read("/proc/self/io");
        let psi = read("/proc/pressure/io");
        let stall = psi
            .lines()
            .next()
            .and_then(|l| l.split_once("total=")?.1.parse().ok());
        let stat = read("/proc/self/stat");
        let ticks = stat.rsplit_once(')').and_then(|(_, fields)| {
            let mut fields = fields.split_whitespace().skip(11);
            fields
                .next()?
                .parse::<u64>()
                .ok()?
                .checked_add(fields.next()?.parse().ok()?)
        });
        Host {
            cpu_pct: usage(previous, next),
            available_pct: counter(&mem, "MemAvailable:")
                .and_then(|v| v.checked_mul(100)?.checked_div(counter(&mem, "MemTotal:")?)),
            swap_in_pages: delta(&mut self.swap, counter(&read("/proc/vmstat"), "pswpin ")),
            io_stall_us: delta(&mut self.io, stall),
            desktop_cpu_ticks: delta(&mut self.process, ticks),
            desktop_rss_kib: counter(&read("/proc/self/status"), "VmRSS:"),
            desktop_read_bytes: delta(&mut self.read, counter(&io, "read_bytes:")),
            desktop_write_bytes: delta(&mut self.written, counter(&io, "write_bytes:")),
        }
    }
}

#[test]
fn resets_and_unavailable_metrics_are_not_zero_load() {
    assert_eq!(
        usage(cpu("cpu  1 0 0 9 0 0 0 0"), cpu("cpu  9 0 0 11 0 0 0 0")),
        Some(80)
    );
    let mut last = Some(10);
    assert_eq!(delta(&mut last, Some(3)), None);
    assert_eq!(delta(&mut last, None), None);
    assert_eq!(delta(&mut last, Some(9)), None);
    assert_eq!(delta(&mut last, Some(12)), Some(3));
}

#[test]
#[ignore = "host sample cost, not a CI timing gate"]
fn sample_cost() {
    let mut sampler = Sampler::default();
    let start = std::time::Instant::now();
    for _ in 0..100 {
        std::hint::black_box(sampler.sample());
    }
    println!("average host read {:?}", start.elapsed() / 100);
}
