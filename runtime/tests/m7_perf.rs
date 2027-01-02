// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.7 performance harness checks: stats math, stopwatch phase breakdown,
//! LRU eviction, and a warm-up + trial launch benchmark over the m3/m5
//! fixtures. Bounds are generous sanity limits only; printed timings are the
//! useful output (run with `--nocapture`).

use minidex_runtime::perf::{
    benchmark, benchmark_launch, build_profile, format_duration, release_mode_hint, LruCache,
    PhaseBreakdown, Stats, Stopwatch,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn stats_math_matches_known_samples() {
    // 1..=20 ms: min=1, max=20, mean=10.5, p95 is the 19th of 20 samples.
    let samples: Vec<Duration> = (1..=20).map(ms).collect();
    let stats = Stats::from_samples(&samples).expect("stats");
    assert_eq!(stats.count, 20);
    assert_eq!(stats.min, ms(1));
    assert_eq!(stats.max, ms(20));
    assert_eq!(stats.mean, Duration::from_nanos(10_500_000));
    assert_eq!(stats.p95, ms(19));
    assert_eq!(
        stats.to_string(),
        "n=20 min=1.000 ms mean=10.500 ms p95=19.000 ms max=20.000 ms"
    );

    // 1..=100 ms: nearest-rank p95 is the 95th sample.
    let samples: Vec<Duration> = (1..=100).map(ms).collect();
    let stats = Stats::from_samples(&samples).expect("stats");
    assert_eq!(stats.count, 100);
    assert_eq!(stats.min, ms(1));
    assert_eq!(stats.max, ms(100));
    assert_eq!(stats.p95, ms(95));
    assert_eq!(stats.mean, Duration::from_nanos(50_500_000));

    // Mean truncates toward zero at nanosecond precision.
    let stats = Stats::from_samples(&[ms(1), ms(2), ms(2)]).expect("stats");
    assert_eq!(stats.mean, Duration::from_nanos(1_666_666));
    assert_eq!(stats.p95, ms(2));

    // Single sample: every statistic equals it.
    let stats = Stats::from_samples(&[ms(7)]).expect("stats");
    assert_eq!(stats.count, 1);
    assert_eq!(stats.min, ms(7));
    assert_eq!(stats.mean, ms(7));
    assert_eq!(stats.p95, ms(7));
    assert_eq!(stats.max, ms(7));

    assert!(Stats::from_samples(&[]).is_none());
}

#[test]
fn phase_breakdown_and_stopwatch_record_named_phases() {
    let mut phases = PhaseBreakdown::new();
    assert!(phases.is_empty());
    phases.record("read", ms(2));
    phases.record("parse", ms(3));
    phases.record("read", ms(1));
    assert_eq!(phases.total(), ms(6));
    assert_eq!(phases.get("read"), Some(ms(3)));
    assert_eq!(phases.get("parse"), Some(ms(3)));
    assert_eq!(phases.get("missing"), None);
    assert_eq!(
        phases.summary(),
        "read=2.000 ms parse=3.000 ms read=1.000 ms | total=6.000 ms"
    );
    let displayed = phases.to_string();
    assert!(displayed.contains("read: 2.000 ms"), "{displayed}");
    assert!(displayed.contains("total: 6.000 ms"), "{displayed}");

    let mut other = PhaseBreakdown::new();
    other.record("write", ms(4));
    phases.merge(&other);
    assert_eq!(phases.phases().len(), 4);
    assert_eq!(phases.total(), ms(10));

    let mut watch = Stopwatch::start();
    std::thread::sleep(Duration::from_millis(2));
    let slept = watch.split("sleep");
    assert!(slept >= ms(2), "sleep phase measured {slept:?}");
    let rest = watch.split("other");
    let elapsed = watch.elapsed();
    assert!(elapsed >= slept + rest);
    let recorded = watch.finish();
    assert_eq!(recorded.phases().len(), 2);
    assert_eq!(recorded.get("sleep"), Some(slept));
    assert_eq!(recorded.get("other"), Some(rest));
    assert_eq!(recorded.total(), slept + rest);
    assert!(recorded.total() <= elapsed);
}

#[test]
fn lru_cache_evicts_least_recently_used_and_tracks_counters() {
    let mut cache = LruCache::new(2);
    assert_eq!(cache.capacity(), 2);
    assert!(cache.is_empty());
    assert_eq!(cache.insert("a", 1), None);
    assert_eq!(cache.insert("b", 2), None);
    assert_eq!(cache.len(), 2);

    // Touching "a" makes "b" the least recently used entry.
    assert_eq!(cache.get(&"a"), Some(&1));
    assert_eq!(cache.hits(), 1);
    assert_eq!(cache.misses(), 0);

    let evicted = cache.insert("c", 3);
    assert_eq!(evicted, Some(("b", 2)));
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.evictions(), 1);
    assert!(cache.contains(&"a"));
    assert!(cache.contains(&"c"));
    assert!(!cache.contains(&"b"));

    // Replacing an existing key never evicts and keeps the cache size.
    assert_eq!(cache.insert("a", 10), None);
    assert_eq!(cache.len(), 2);
    assert_eq!(cache.evictions(), 1);
    assert_eq!(cache.get(&"a"), Some(&10));

    // Misses are counted and do not disturb contents.
    assert_eq!(cache.get(&"b"), None);
    assert_eq!(cache.misses(), 1);
    assert_eq!(cache.hits(), 2);

    // `peek` does not refresh recency.
    let mut peek_cache = LruCache::new(2);
    assert_eq!(peek_cache.insert("x", 1), None);
    assert_eq!(peek_cache.insert("y", 2), None);
    assert_eq!(peek_cache.peek(&"x"), Some(&1));
    assert_eq!(peek_cache.insert("z", 3), Some(("x", 1)));
    assert_eq!(peek_cache.get(&"y"), Some(&2));
    assert_eq!(peek_cache.get(&"z"), Some(&3));

    // Zero-capacity cache retains nothing.
    let mut zero = LruCache::new(0);
    assert_eq!(zero.insert("k", 1), Some(("k", 1)));
    assert!(zero.is_empty());
    assert_eq!(zero.evictions(), 1);

    // Remove and clear.
    assert_eq!(cache.remove(&"c"), Some(3));
    assert_eq!(cache.len(), 1);
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.evictions(), 1);
}

#[test]
fn lru_cache_stays_bounded_under_many_inserts() {
    let mut cache = LruCache::new(16);
    for i in 0..1000u32 {
        cache.insert(i, i * 2);
        assert!(cache.len() <= 16);
    }
    assert_eq!(cache.len(), 16);
    assert_eq!(cache.evictions(), 1000 - 16);
    // Most recent keys survive, oldest were evicted.
    for i in 984..1000u32 {
        assert_eq!(cache.get(&i), Some(&(i * 2)));
    }
    assert_eq!(cache.get(&0), None);
    assert_eq!(cache.hits(), 16);
    assert_eq!(cache.misses(), 1);
}

#[test]
fn benchmark_harness_runs_warmup_then_trials() {
    let mut calls = 0u32;
    let report = benchmark("noop", 2, 3, || {
        calls += 1;
        Ok(())
    })
    .expect("noop benchmark");
    assert_eq!(calls, 5);
    assert_eq!(report.label, "noop");
    assert_eq!(report.warmup.len(), 2);
    assert_eq!(report.trials.len(), 3);
    assert_eq!(report.stats().expect("stats").count, 3);
    assert!(report.summary().starts_with("noop: warmup=2 trials=3 :: n=3"));

    let mut attempts = 0u32;
    let err = benchmark("flaky", 0, 2, || {
        attempts += 1;
        if attempts == 2 {
            Err("boom".to_string())
        } else {
            Ok(())
        }
    })
    .expect_err("trial failure propagates");
    assert!(err.contains("trial 1 failed: boom"), "{err}");

    assert!(benchmark("zero", 0, 0, || Ok(())).is_err());
}

#[test]
fn launch_benchmark_warms_up_and_stays_within_sanity_bound() {
    println!("profile: {}", build_profile());
    println!("{}", release_mode_hint());
    for name in ["m3.apk", "m5.apk"] {
        let path = fixture(name);
        assert!(path.exists(), "missing fixture {}", path.display());
        let report = benchmark_launch(&path, 1, 5)
            .unwrap_or_else(|e| panic!("launch benchmark for {name}: {e}"));
        assert_eq!(report.warmup.len(), 1, "{name}: warm-up count");
        assert_eq!(report.trials.len(), 5, "{name}: trial count");
        let stats = report.stats().expect("trial stats");
        assert_eq!(stats.count, 5);
        assert!(stats.min > Duration::ZERO, "{name}: timings are non-zero");
        assert!(stats.min <= stats.mean && stats.mean <= stats.max);
        assert!(stats.p95 >= stats.min && stats.p95 <= stats.max);

        // Generous sanity bound: 5 launches must finish well under 180s on debug CI.
        let total: Duration = report.trials.iter().sum();
        assert!(
            total < Duration::from_secs(180),
            "{name}: 5 launches took {} (expected < 180 s)",
            format_duration(total)
        );

        println!("{}", report.summary());
        println!(
            "  warm-up: {} | 5-trial total: {}",
            format_duration(report.warmup[0]),
            format_duration(total)
        );
    }
}
