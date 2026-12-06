use super::*;

const HOUR: u64 = 3_600_000;

fn sample(at_ms: u64, cpu: f64, mem_gib: u64, disk_gib: u64) -> CostSample {
    CostSample {
        at_ms,
        cpu_busy_secs: cpu,
        mem_used_bytes: mem_gib << 30,
        disk_used_bytes: disk_gib << 30,
    }
}

#[test]
fn an_hour_at_known_use_costs_exactly_the_list_price() {
    let model = CostModel::new(PriceRates::boxd_list());
    // One full vCPU busy for an hour, 2 GiB in use, 20 GiB written.
    let cost = model.between(&sample(0, 0.0, 2, 20), &sample(HOUR, 3600.0, 2, 20));
    let expected = 0.039 + 2.0 * 0.012 + 20.0 * 0.000_08;
    assert!((cost - expected).abs() < 1e-12, "{cost} vs {expected}");
}

#[test]
fn idle_reserved_cores_cost_nothing() {
    let model = CostModel::new(PriceRates::boxd_list());
    let cost = model.between(&sample(0, 100.0, 0, 0), &sample(HOUR, 100.0, 0, 0));
    assert!(cost.abs() < 1e-12);
}

#[test]
fn the_estimate_starts_where_the_meter_ends() {
    let model = CostModel::new(PriceRates::boxd_list());
    let reading = UsageReading {
        usage: VmUsage {
            cost_micro: 410_000,
            until_ms: HOUR,
            ..VmUsage::default()
        },
        currency: "eur".into(),
    };
    let samples = [
        sample(0, 0.0, 2, 20),
        sample(HOUR, 3600.0, 2, 20),
        sample(2 * HOUR, 7200.0, 2, 20),
    ];
    let estimate = model.estimate(Some(&reading), &samples);
    let hour = 0.039 + 0.024 + 0.0016;
    assert!((estimate.metered - 0.41).abs() < 1e-12);
    assert!((estimate.estimated - hour).abs() < 1e-12, "{estimate:?}");
    assert!((estimate.per_hour - hour).abs() < 1e-12);
    assert!((estimate.total() - (0.41 + hour)).abs() < 1e-12);
    // Replaying the same inputs gives the same figure.
    assert_eq!(model.estimate(Some(&reading), &samples), estimate);
}

#[test]
fn a_complete_reading_is_final() {
    let model = CostModel::new(PriceRates::boxd_list());
    let reading = UsageReading {
        usage: VmUsage {
            cost_micro: 1_000_000,
            complete: true,
            until_ms: 0,
            ..VmUsage::default()
        },
        currency: "usd".into(),
    };
    let estimate = model.estimate(
        Some(&reading),
        &[sample(0, 0.0, 1, 1), sample(HOUR, 3600.0, 1, 1)],
    );
    assert!(estimate.estimated.abs() < 1e-12);
    assert_eq!(estimate.currency, "usd");
}

#[test]
fn overrides_apply() {
    let config = CloudConfig {
        price_vcpu_hour: Some(1.0),
        ..CloudConfig::defaults()
    };
    let model = CostModel::from_config(&config);
    assert!((model.rates().vcpu_hour - 1.0).abs() < f64::EPSILON);
    assert!((model.rates().mem_gib_hour - 0.012).abs() < f64::EPSILON);
}

#[test]
fn the_latest_complete_reading_wins() {
    let row = |event, until_ms, cost_micro, complete| VmPayload {
        usage: Some(VmUsage {
            cost_micro,
            until_ms,
            complete,
            ..VmUsage::default()
        }),
        currency: Some("eur".into()),
        ..VmPayload::new(event, "id", "m")
    };
    let rows = vec![
        row(VmEvent::Usage, 10, 100, false),
        row(VmEvent::Destroyed, 20, 300, true),
        row(VmEvent::Usage, 30, 200, false),
        VmPayload::new(VmEvent::Hibernated, "id", "m"),
    ];
    assert_eq!(latest_reading(&rows).map(|r| r.usage.cost_micro), Some(300));
    assert_eq!(latest_reading(&[]), None);
}

/// One vCPU busy, 2 GiB in use and 20 GiB written, sampled every
/// `every_ms` from `from_ms`, `count` times.
fn busy(from_ms: u64, every_ms: u64, count: u64) -> Vec<CostSample> {
    (0..count)
        .map(|i| {
            let at_ms = from_ms + i * every_ms;
            #[allow(clippy::cast_precision_loss)]
            sample(at_ms, at_ms as f64 / 1000.0, 2, 20)
        })
        .collect()
}

fn fed(model: &CostModel, samples: &[CostSample]) -> CostMeter {
    let mut meter = CostMeter::default();
    for sample in samples {
        meter.add(model, *sample);
    }
    meter
}

fn summed(model: &CostModel, samples: &[CostSample]) -> f64 {
    samples
        .windows(2)
        .map(|p| model.between(&p[0], &p[1]))
        .sum()
}

fn accrued(cost_micro: i64, until_ms: u64) -> VmPayload {
    VmPayload {
        usage: Some(VmUsage {
            cost_micro,
            until_ms,
            ..VmUsage::default()
        }),
        currency: Some("eur".into()),
        ..VmPayload::new(VmEvent::Accrued, "id", "m")
    }
}

#[test]
fn the_meter_prices_each_sample_as_the_pairs_sum_and_past_an_hour() {
    let model = CostModel::new(PriceRates::boxd_list());
    // Two hours of 5 s samples: more than the hub keeps.
    let samples = busy(0, 5_000, 1_441);
    let meter = fed(&model, &samples);
    let expected = summed(&model, &samples);
    assert!(
        (meter.total() - expected).abs() < 1e-9,
        "{} vs {expected}",
        meter.total()
    );
    let hour = 0.039 + 0.024 + 0.0016;
    assert!((meter.total() - 2.0 * hour).abs() < 1e-9);
    assert!((meter.estimate(&model).per_hour - hour).abs() < 1e-9);
}

#[test]
fn a_long_gap_or_a_sleep_is_not_priced() {
    let model = CostModel::new(PriceRates::boxd_list());
    let mut samples = busy(0, 5_000, 13);
    samples.extend(busy(60_000 + MAX_GAP_MS + 1, 5_000, 13));
    let meter = fed(&model, &samples);
    let awake = summed(&model, &samples[..13]) + summed(&model, &samples[13..]);
    assert!((meter.total() - awake).abs() < 1e-12);

    let mut slept = fed(&model, &samples[..13]);
    slept.pause();
    assert!(slept.estimate(&model).per_hour.abs() < f64::EPSILON);
    slept.add(&model, samples[13]);
    assert!((slept.total() - summed(&model, &samples[..13])).abs() < 1e-12);
}

#[test]
fn the_recorded_total_survives_a_restart_and_is_written_only_when_it_grew() {
    let model = CostModel::new(PriceRates::boxd_list());
    let before = busy(0, 5_000, 100);
    let mut first = fed(&model, &before);
    assert_eq!(
        first.take_unrecorded(&model),
        None,
        "not before the ledger was read"
    );
    first.resume(&model, &[], &before);
    let row = first.take_unrecorded(&model).expect("a total to record");
    assert_eq!(first.take_unrecorded(&model), None, "unchanged");
    let recorded = accrued(row.usage.cost_micro, row.usage.until_ms);

    // A new hub: samples start afresh after the row.
    let after = busy(row.usage.until_ms + 600_000, 5_000, 20);
    let mut second = fed(&model, &after);
    second.resume(&model, &[recorded], &after);
    let expected = row.usage.cost() + summed(&model, &after);
    assert!(
        (second.total() - expected).abs() < 1e-9,
        "{}",
        second.total()
    );
    assert_eq!(second.estimate(&model).currency, "eur");
    assert!(second.take_unrecorded(&model).is_some(), "it grew");
}

#[test]
fn a_newer_reading_rebases_the_meter_and_an_older_one_does_not() {
    let model = CostModel::new(PriceRates::boxd_list());
    let samples = busy(0, 5_000, 200);
    let mut meter = fed(&model, &samples);
    let until_ms = samples[100].at_ms;
    let reading = |cost_micro, until_ms| UsageReading {
        usage: VmUsage {
            cost_micro,
            until_ms,
            ..VmUsage::default()
        },
        currency: "eur".into(),
    };
    meter.settle(&model, &reading(500_000, until_ms), &samples);
    let expected = 0.5 + summed(&model, &samples[100..]);
    assert!((meter.total() - expected).abs() < 1e-9);
    let estimate = meter.estimate(&model);
    assert!((estimate.metered - 0.5).abs() < 1e-12);
    assert!((estimate.total() - expected).abs() < 1e-9);

    meter.settle(&model, &reading(100_000, samples[50].at_ms), &samples);
    assert!(
        (meter.total() - expected).abs() < 1e-9,
        "an older reading changes nothing"
    );
}
