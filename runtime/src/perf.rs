// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.7 performance measurement utilities.
//!
//! This module is additive and has no effect on runtime behaviour:
//!
//! - [`Stopwatch`] / [`PhaseBreakdown`] time named phases of a run and report
//!   a per-phase breakdown.
//! - [`Stats`] summarizes repeated samples with `min`, `mean`, `p95` and `max`.
//! - [`benchmark`] runs a warm-up pass plus trials for any fallible closure,
//!   and [`benchmark_launch`] does the same for an APK cold launch through
//!   [`crate::android::AppSession::launch`].
//! - [`LruCache`] is a bounded least-recently-used cache intended for method
//!   resolution or decoded resources; see the adoption notes below.
//!
//! ## Running benchmarks
//!
//! `tests/m7_perf.rs` runs a warm-up plus five launch trials for `m3.apk` and
//! `m5.apk` and prints a summary:
//!
//! ```text
//! cargo test --test m7_perf -- --nocapture
//! cargo test --release --test m7_perf -- --nocapture
//! ```
//!
//! Debug builds are unoptimized; [`release_mode_hint`] returns a one-line
//! reminder of the profile the current binary was built with.
//!
//! ## Adopting [`LruCache`] in `vm.rs`
//!
//! The VM's resolution caches (`class_cache`, `method_cache`, `field_cache`)
//! are unbounded `HashMap`s whose key space is fixed for a `Vm`'s lifetime.
//! They can be swapped for [`LruCache`] without changing resolution
//! semantics:
//!
//! ```text
//! // before
//! method_cache: RefCell<HashMap<MethodCacheKey, MethodCacheEntry>>,
//! // after
//! method_cache: RefCell<LruCache<MethodCacheKey, MethodCacheEntry>>,
//! ```
//!
//! - `resolve_method` becomes `self.method_cache.borrow_mut().get(&key)`
//!   (hit) and `.insert(key, result)` (fill); `get` refreshes recency, and
//!   the existing `method_hits`/`method_misses` cells can map onto the
//!   cache's own [`LruCache::hits`]/[`LruCache::misses`] counters.
//! - A capacity a few times the number of distinct methods an app touches
//!   (for example 4096–8192) bounds memory for huge apps while keeping the
//!   hot working set resident.
//! - Cache entries are pure lookup results keyed by immutable descriptors, so
//!   evicting one only costs a re-resolution and never changes behaviour.
//! - Decoded resources (parsed `resources.arsc` entries, decoded bitmaps) can
//!   use the same type keyed by resource id or asset path, capped by count or
//!   a byte budget estimated by the caller.
//!
//! Eviction scans the map (`O(capacity)` per eviction) because entries are
//! bounded and small; if profiling ever shows this matters, swap in a linked
//! list or an index heap behind the same API.

use crate::android::AppSession;
use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::path::Path;
use std::time::{Duration, Instant};

/// Formats a duration with a fixed three-decimal unit (`ns`, `us`, `ms`, `s`).
pub fn format_duration(duration: Duration) -> String {
    let ns = duration.as_nanos();
    if ns < 1_000 {
        format!("{ns} ns")
    } else if ns < 1_000_000 {
        format!("{:.3} us", ns as f64 / 1_000.0)
    } else if ns < 1_000_000_000 {
        format!("{:.3} ms", ns as f64 / 1_000_000.0)
    } else {
        format!("{:.3} s", duration.as_secs_f64())
    }
}

/// One named duration inside a [`PhaseBreakdown`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Phase {
    pub name: String,
    pub duration: Duration,
}

/// Named phase timings collected during one run.
#[derive(Debug, Clone, Default)]
pub struct PhaseBreakdown {
    phases: Vec<Phase>,
}

impl PhaseBreakdown {
    pub fn new() -> Self {
        Self::default()
    }

    /// Appends a phase; repeated names are kept as separate entries and summed
    /// by [`PhaseBreakdown::get`].
    pub fn record(&mut self, name: impl Into<String>, duration: Duration) {
        self.phases.push(Phase {
            name: name.into(),
            duration,
        });
    }

    pub fn phases(&self) -> &[Phase] {
        &self.phases
    }

    pub fn is_empty(&self) -> bool {
        self.phases.is_empty()
    }

    /// Sum of all recorded phase durations.
    pub fn total(&self) -> Duration {
        self.phases
            .iter()
            .fold(Duration::ZERO, |acc, p| acc + p.duration)
    }

    /// Sum of every phase recorded under `name`.
    pub fn get(&self, name: &str) -> Option<Duration> {
        let mut total = Duration::ZERO;
        let mut found = false;
        for phase in &self.phases {
            if phase.name == name {
                total += phase.duration;
                found = true;
            }
        }
        found.then_some(total)
    }

    pub fn merge(&mut self, other: &PhaseBreakdown) {
        self.phases.extend(other.phases.iter().cloned());
    }

    /// Single-line summary: `read=1.000 ms parse=2.000 ms | total=3.000 ms`.
    pub fn summary(&self) -> String {
        if self.phases.is_empty() {
            return format!("(no phases) | total={}", format_duration(self.total()));
        }
        let parts: Vec<String> = self
            .phases
            .iter()
            .map(|p| format!("{}={}", p.name, format_duration(p.duration)))
            .collect();
        format!("{} | total={}", parts.join(" "), format_duration(self.total()))
    }
}

impl fmt::Display for PhaseBreakdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for phase in &self.phases {
            writeln!(f, "{}: {}", phase.name, format_duration(phase.duration))?;
        }
        write!(f, "total: {}", format_duration(self.total()))
    }
}

/// Monotonic stopwatch that records named phase splits.
///
/// Each [`Stopwatch::split`] records the time since the previous split (or the
/// start) under the given name.
#[derive(Debug, Clone)]
pub struct Stopwatch {
    start: Instant,
    last: Instant,
    breakdown: PhaseBreakdown,
}

impl Stopwatch {
    pub fn start() -> Self {
        let now = Instant::now();
        Self {
            start: now,
            last: now,
            breakdown: PhaseBreakdown::new(),
        }
    }

    /// Records the time elapsed since the previous split (or the start) as
    /// `name` and returns it.
    pub fn split(&mut self, name: impl Into<String>) -> Duration {
        let now = Instant::now();
        let delta = now.saturating_duration_since(self.last);
        self.last = now;
        self.breakdown.record(name, delta);
        delta
    }

    /// Total time since the stopwatch started, including unsplit time.
    pub fn elapsed(&self) -> Duration {
        self.start.elapsed()
    }

    pub fn breakdown(&self) -> &PhaseBreakdown {
        &self.breakdown
    }

    /// Consumes the stopwatch and returns the recorded phases.
    pub fn finish(self) -> PhaseBreakdown {
        self.breakdown
    }
}

/// Summary statistics over repeated samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub count: usize,
    pub min: Duration,
    pub mean: Duration,
    pub p95: Duration,
    pub max: Duration,
}

impl Stats {
    /// Computes `min`, `mean`, nearest-rank `p95` and `max` over `samples`.
    /// Returns `None` for an empty slice.
    pub fn from_samples(samples: &[Duration]) -> Option<Stats> {
        if samples.is_empty() {
            return None;
        }
        let mut sorted = samples.to_vec();
        sorted.sort_unstable();
        let count = sorted.len();
        let total: u128 = sorted.iter().map(|d| d.as_nanos()).sum();
        let mean = Duration::from_nanos((total / count as u128) as u64);
        // Nearest-rank percentile: rank = ceil(0.95 * count), 1-based.
        let rank = (count * 95).div_ceil(100);
        let p95 = sorted[rank - 1];
        Some(Stats {
            count,
            min: sorted[0],
            mean,
            p95,
            max: sorted[count - 1],
        })
    }
}

impl fmt::Display for Stats {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "n={} min={} mean={} p95={} max={}",
            self.count,
            format_duration(self.min),
            format_duration(self.mean),
            format_duration(self.p95),
            format_duration(self.max)
        )
    }
}

/// Outcome of one [`benchmark`] run: warm-up and trial timings.
#[derive(Debug, Clone, Default)]
pub struct BenchmarkReport {
    pub label: String,
    pub warmup: Vec<Duration>,
    pub trials: Vec<Duration>,
}

impl BenchmarkReport {
    /// Statistics over the trial samples only (warm-up excluded).
    pub fn stats(&self) -> Option<Stats> {
        Stats::from_samples(&self.trials)
    }

    pub fn summary(&self) -> String {
        match self.stats() {
            Some(stats) => format!(
                "{}: warmup={} trials={} :: {}",
                self.label,
                self.warmup.len(),
                stats.count,
                stats
            ),
            None => format!("{}: warmup={} trials=0", self.label, self.warmup.len()),
        }
    }
}

impl fmt::Display for BenchmarkReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.summary())
    }
}

/// Runs `warmup` untimed-for-stats calls followed by `trials` timed calls of
/// `run`, returning all recorded timings. Warm-up timings are kept separately
/// in [`BenchmarkReport::warmup`] and are not part of [`BenchmarkReport::stats`].
///
/// Returns an error if `trials` is zero or if any call fails.
pub fn benchmark<F, R>(
    label: &str,
    warmup: usize,
    trials: usize,
    mut run: F,
) -> Result<BenchmarkReport, String>
where
    F: FnMut() -> Result<R, String>,
{
    if trials == 0 {
        return Err(format!("benchmark {label}: trials must be at least 1"));
    }
    let mut warmup_times = Vec::with_capacity(warmup);
    for i in 0..warmup {
        let start = Instant::now();
        run().map_err(|e| format!("{label}: warmup {i} failed: {e}"))?;
        warmup_times.push(start.elapsed());
    }
    let mut timings = Vec::with_capacity(trials);
    for i in 0..trials {
        let start = Instant::now();
        run().map_err(|e| format!("{label}: trial {i} failed: {e}"))?;
        timings.push(start.elapsed());
    }
    Ok(BenchmarkReport {
        label: label.to_string(),
        warmup: warmup_times,
        trials: timings,
    })
}

/// Time one cold launch of `apk_path` through [`AppSession::launch`],
/// dropping the session before stopping the clock.
pub fn launch_duration(apk_path: &Path) -> Result<Duration, String> {
    let mut out: Vec<u8> = Vec::new();
    let start = Instant::now();
    {
        let session = AppSession::launch(apk_path, &mut out)?;
        drop(session);
    }
    Ok(start.elapsed())
}

/// Benchmarks cold APK launch (`warmup` + `trials` launches) and reports the
/// trial timings.
pub fn benchmark_launch(
    apk_path: &Path,
    warmup: usize,
    trials: usize,
) -> Result<BenchmarkReport, String> {
    let label = apk_path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("apk")
        .to_string();
    benchmark(&label, warmup, trials, || launch_duration(apk_path))
}

/// `"debug"` or `"release"`, depending on how this binary was compiled.
pub fn build_profile() -> &'static str {
    if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    }
}

/// One-line reminder that unoptimized debug timings are not representative.
pub fn release_mode_hint() -> &'static str {
    if cfg!(debug_assertions) {
        "debug profile: timings are unoptimized; rerun with `cargo test --release --test m7_perf -- --nocapture` or `cargo run --release --bin apkrun -- <app.apk>` for representative numbers"
    } else {
        "release profile: timings reflect optimized code"
    }
}

/// Bounded least-recently-used cache.
///
/// `get` refreshes recency and updates hit/miss counters; `peek` and
/// `contains` do not. `insert` returns the evicted `(key, value)` pair when
/// the cache was full, otherwise `None`. Capacity `0` never retains entries.
#[derive(Debug, Clone)]
pub struct LruCache<K, V> {
    capacity: usize,
    entries: HashMap<K, (V, u64)>,
    clock: u64,
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl<K: Eq + Hash + Clone, V> LruCache<K, V> {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::new(),
            clock: 0,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }

    pub fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Returns the value for `key` and marks it most recently used.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        self.clock += 1;
        let stamp = self.clock;
        match self.entries.get_mut(key) {
            Some(slot) => {
                slot.1 = stamp;
                self.hits += 1;
                Some(&slot.0)
            }
            None => {
                self.misses += 1;
                None
            }
        }
    }

    /// Returns the value for `key` without changing recency or counters.
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.entries.get(key).map(|slot| &slot.0)
    }

    pub fn contains(&self, key: &K) -> bool {
        self.entries.contains_key(key)
    }

    /// Inserts or replaces `key`. Returns the evicted entry when inserting a
    /// new key pushed the cache over capacity; replacing an existing key never
    /// evicts.
    pub fn insert(&mut self, key: K, value: V) -> Option<(K, V)> {
        self.clock += 1;
        let stamp = self.clock;
        if let Some(slot) = self.entries.get_mut(&key) {
            slot.0 = value;
            slot.1 = stamp;
            return None;
        }
        if self.capacity == 0 {
            self.evictions += 1;
            return Some((key, value));
        }
        let mut evicted = None;
        if self.entries.len() >= self.capacity {
            let oldest = self
                .entries
                .iter()
                .min_by_key(|(_, (_, stamp))| *stamp)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                if let Some((old_value, _)) = self.entries.remove(&oldest) {
                    self.evictions += 1;
                    evicted = Some((oldest, old_value));
                }
            }
        }
        self.entries.insert(key, (value, stamp));
        evicted
    }

    pub fn remove(&mut self, key: &K) -> Option<V> {
        self.entries.remove(key).map(|(value, _)| value)
    }

    /// Drops every entry; hit/miss/eviction counters are cumulative and kept.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_duration_units() {
        assert_eq!(format_duration(Duration::from_nanos(250)), "250 ns");
        assert_eq!(format_duration(Duration::from_nanos(2_500)), "2.500 us");
        assert_eq!(format_duration(Duration::from_nanos(1_500_000)), "1.500 ms");
        assert_eq!(format_duration(Duration::from_millis(1_500)), "1.500 s");
    }

    #[test]
    fn stats_are_empty_safe() {
        assert!(Stats::from_samples(&[]).is_none());
    }
}
