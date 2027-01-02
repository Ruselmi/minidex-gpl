// SPDX-License-Identifier: GPL-3.0-or-later
//! M7.7 bounded cache module: LRU eviction order and stats, SLRU
//! generations, and the method/resource wrapper caches.

use minidex_runtime::cache::{CacheStats, Lru, MethodKey, MethodResolutionCache, ResourceCache, Slru};

fn keys_of<K: Clone + Eq + std::hash::Hash, V>(lru: &Lru<K, V>) -> Vec<K> {
    lru.iter().map(|(key, _)| key.clone()).collect()
}

#[test]
fn lru_put_get_and_stats() {
    let mut lru: Lru<String, i32> = Lru::new(3);
    assert_eq!(lru.capacity(), 3);
    assert!(lru.is_empty());
    assert_eq!(lru.get(&"a".to_string()), None);
    assert_eq!(
        lru.stats(),
        CacheStats {
            hits: 0,
            misses: 1,
            evictions: 0,
            len: 0,
            capacity: 3
        }
    );

    assert_eq!(lru.put("a".to_string(), 1), None);
    assert_eq!(lru.put("b".to_string(), 2), None);
    assert_eq!(lru.put("c".to_string(), 3), None);
    assert_eq!(lru.len(), 3);
    // Cache is full: inserting "d" evicts the least-recently-used entry "a".
    assert_eq!(lru.put("d".to_string(), 4), Some(("a".to_string(), 1)));
    assert!(!lru.contains(&"a".to_string()));

    assert_eq!(lru.peek(&"b".to_string()), Some(&2));
    assert_eq!(lru.get(&"b".to_string()), Some(&2));
    assert_eq!(keys_of(&lru), vec!["c", "d", "b"]);

    let stats = lru.stats();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.evictions, 1);
    assert_eq!(stats.len, 3);
    assert_eq!(stats.capacity, 3);
    assert_eq!(stats.lookups(), 2);
    assert!((stats.hit_rate() - 0.5).abs() < 1e-12);
}

#[test]
fn lru_get_refreshes_recency_before_eviction() {
    let mut lru = Lru::new(2);
    lru.put("a", 1);
    lru.put("b", 2);
    assert_eq!(lru.get(&"a"), Some(&1));
    // "a" was refreshed, so "b" is now the eviction victim.
    assert_eq!(lru.put("c", 3), Some(("b", 2)));
    assert!(lru.contains(&"a"));
    assert!(lru.contains(&"c"));
    assert!(!lru.contains(&"b"));

    let stats = lru.stats();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 0);
    assert_eq!(stats.evictions, 1);
}

#[test]
fn lru_update_existing_key_does_not_evict() {
    let mut lru = Lru::new(1);
    assert_eq!(lru.put("a", 1), None);
    assert_eq!(lru.put("a", 2), None);
    assert_eq!(lru.len(), 1);
    assert_eq!(lru.get(&"a"), Some(&2));
    assert_eq!(lru.stats().evictions, 0);
}

#[test]
fn lru_peek_and_contains_do_not_touch_recency_or_stats() {
    let mut lru = Lru::new(2);
    lru.put("a", 1);
    lru.put("b", 2);
    assert_eq!(lru.peek(&"a"), Some(&1));
    assert!(lru.contains(&"a"));
    assert_eq!(lru.stats().lookups(), 0);
    // peek/contains did not promote "a", so "a" is still evicted first.
    assert_eq!(lru.put("c", 3), Some(("a", 1)));
}

#[test]
fn lru_remove_pop_and_clear() {
    let mut lru: Lru<u32, u32> = Lru::new(3);
    lru.put(1, 10);
    lru.put(2, 20);
    lru.put(3, 30);
    lru.get(&1);

    assert_eq!(lru.remove(&2), Some(20));
    assert_eq!(lru.remove(&2), None);
    assert_eq!(lru.len(), 2);

    // Explicit removals never count as evictions.
    assert_eq!(lru.stats().evictions, 0);

    // Remaining recency order is 3 (LRU) then 1 (MRU).
    assert_eq!(lru.pop_lru(), Some((3, 30)));
    assert_eq!(lru.pop_mru(), Some((1, 10)));
    assert_eq!(lru.pop_lru(), None);
    assert!(lru.is_empty());

    lru.put(4, 40);
    lru.get(&4);
    lru.clear();
    assert_eq!(lru.len(), 0);
    assert_eq!(lru.peek(&4), None);
    // clear keeps recorded stats; reset_stats clears them.
    assert_eq!(lru.stats().hits, 2);
    lru.reset_stats();
    assert_eq!(lru.stats().hits, 0);
    assert_eq!(lru.stats().misses, 0);
}

#[test]
fn lru_capacity_zero_stores_nothing() {
    let mut lru: Lru<&'static str, i32> = Lru::new(0);
    assert_eq!(lru.capacity(), 0);
    assert_eq!(lru.put("a", 1), Some(("a", 1)));
    assert_eq!(lru.put("b", 2), Some(("b", 2)));
    assert_eq!(lru.len(), 0);
    assert!(lru.is_empty());
    assert_eq!(lru.get(&"a"), None);
    assert_eq!(lru.peek(&"b"), None);
    assert!(!lru.contains(&"a"));
    assert_eq!(lru.pop_lru(), None);

    let stats = lru.stats();
    assert_eq!(stats.hits, 0);
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.evictions, 2);
    assert_eq!(stats.len, 0);
    assert_eq!(stats.capacity, 0);
    assert_eq!(stats.hit_rate(), 0.0);

    // Growing from zero makes the cache usable again.
    assert_eq!(lru.resize(2), 0);
    assert_eq!(lru.put("a", 1), None);
    assert_eq!(lru.put("b", 2), None);
    assert_eq!(lru.get(&"a"), Some(&1));
    assert_eq!(lru.len(), 2);
}

#[test]
fn lru_resize_shrinks_lru_first_and_grows_without_eviction() {
    let mut lru: Lru<char, i32> = Lru::new(4);
    for (k, v) in [('a', 1), ('b', 2), ('c', 3), ('d', 4)] {
        lru.put(k, v);
    }
    // Recency order becomes b, c, d, a.
    assert_eq!(lru.get(&'a'), Some(&1));

    assert_eq!(lru.resize(2), 2);
    assert_eq!(lru.len(), 2);
    assert_eq!(lru.capacity(), 2);
    assert_eq!(lru.stats().evictions, 2);
    // The two least-recently-used entries (b, c) were dropped.
    assert_eq!(keys_of(&lru), vec!['d', 'a']);

    assert_eq!(lru.resize(8), 0);
    assert_eq!(lru.put('e', 5), None);
    assert_eq!(lru.put('f', 6), None);
    assert_eq!(lru.len(), 4);
    assert_eq!(lru.stats().evictions, 2);

    // Shrinking to zero drops everything and counts the evictions.
    assert_eq!(lru.resize(0), 4);
    assert!(lru.is_empty());
}

#[test]
fn lru_hit_rate_on_empty_cache() {
    let lru: Lru<u32, u32> = Lru::new(4);
    let stats = lru.stats();
    assert_eq!(stats.lookups(), 0);
    assert_eq!(stats.hit_rate(), 0.0);
    assert_eq!(
        stats,
        CacheStats {
            hits: 0,
            misses: 0,
            evictions: 0,
            len: 0,
            capacity: 4
        }
    );
}

struct RefLru {
    entries: Vec<(u32, u32)>,
    capacity: usize,
}

impl RefLru {
    fn new(capacity: usize) -> Self {
        RefLru {
            entries: Vec::new(),
            capacity,
        }
    }

    fn get(&mut self, key: u32) -> Option<u32> {
        let pos = self.entries.iter().position(|(k, _)| *k == key)?;
        let entry = self.entries.remove(pos);
        let value = entry.1;
        self.entries.push(entry);
        Some(value)
    }

    fn put(&mut self, key: u32, value: u32) {
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            self.entries.remove(pos);
        }
        self.entries.push((key, value));
        if self.entries.len() > self.capacity {
            self.entries.remove(0);
        }
    }
}

#[test]
fn lru_matches_reference_model_under_mixed_operations() {
    let capacities = [0usize, 1, 2, 3, 5, 8];
    for capacity in capacities {
        let mut lru: Lru<u32, u32> = Lru::new(capacity);
        let mut model = RefLru::new(capacity);
        let mut state: u64 = 0x9e37_79b9_7f4a_7c15 ^ capacity as u64;
        let mut next = || {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (state >> 33) as u32
        };
        for step in 0..4000u32 {
            let key = next() % 9;
            if next() & 1 == 0 {
                assert_eq!(
                    lru.get(&key),
                    model.get(key).as_ref(),
                    "get mismatch at step {step}, capacity {capacity}, key {key}"
                );
            } else {
                let value = next();
                let expected_victim = if capacity == 0 {
                    Some((key, value))
                } else if model.entries.iter().any(|(k, _)| *k == key) {
                    None
                } else if model.entries.len() >= capacity {
                    Some(model.entries[0])
                } else {
                    None
                };
                model.put(key, value);
                assert_eq!(
                    lru.put(key, value),
                    expected_victim,
                    "put victim mismatch at step {step}, capacity {capacity}, key {key}"
                );
            }
            assert_eq!(
                keys_of(&lru),
                model.entries.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
                "order mismatch at step {step}, capacity {capacity}"
            );
            assert_eq!(lru.len(), model.entries.len());
            assert!(lru.len() <= capacity);
        }
        assert_eq!(lru.stats().len, model.entries.len());
        assert_eq!(lru.stats().capacity, capacity);
    }
}

#[test]
fn method_cache_hits_misses_and_remove() {
    let mut cache: MethodResolutionCache<(u32, u32)> = MethodResolutionCache::new(2);
    assert_eq!(cache.get("Lfoo;", "bar", "(I)V"), None);
    assert_eq!(cache.put("Lfoo;", "bar", "(I)V", (1, 2)), None);
    assert_eq!(cache.get("Lfoo;", "bar", "(I)V"), Some(&(1, 2)));
    // Same class and name but a different prototype is a distinct key.
    assert_eq!(cache.get("Lfoo;", "bar", "()V"), None);
    assert!(cache.contains("Lfoo;", "bar", "(I)V"));

    let stats = cache.stats();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 2);
    assert_eq!(stats.len, 1);
    assert_eq!(stats.capacity, 2);

    assert_eq!(cache.remove("Lfoo;", "bar", "(I)V"), Some((1, 2)));
    assert_eq!(cache.remove("Lfoo;", "bar", "(I)V"), None);
    assert!(cache.is_empty());
    assert_eq!(cache.stats().evictions, 0);

    cache.put("La;", "x", "()V", (3, 4));
    cache.clear();
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.stats().hits, 1);
    cache.reset_stats();
    assert_eq!(cache.stats(), CacheStats {
        hits: 0,
        misses: 0,
        evictions: 0,
        len: 0,
        capacity: 2
    });
}

#[test]
fn method_cache_eviction_and_resize() {
    let mut cache: MethodResolutionCache<u32> = MethodResolutionCache::new(2);
    assert_eq!(cache.put("LA;", "a", "()V", 1), None);
    assert_eq!(cache.put("LB;", "b", "()V", 2), None);
    // Touch the first entry so the second becomes the eviction victim.
    assert_eq!(cache.get("LA;", "a", "()V"), Some(&1));
    assert_eq!(cache.put("LC;", "c", "()V", 3), Some(2));
    assert!(!cache.contains("LB;", "b", "()V"));
    assert!(cache.contains("LA;", "a", "()V"));
    assert!(cache.contains("LC;", "c", "()V"));

    // Recency is LB, LA, LC after the updates; LB was evicted above and the
    // resize(1) drops the least-recently-used of the rest, LA.
    assert_eq!(cache.resize(1), 1);
    assert_eq!(cache.len(), 1);
    assert!(cache.contains("LC;", "c", "()V"));
    assert!(!cache.contains("LA;", "a", "()V"));
    assert_eq!(cache.stats().evictions, 2);
    assert_eq!(cache.capacity(), 1);
}

#[test]
fn method_cache_keys_are_unambiguous() {
    // Naive NUL-joined keys would collide for these tuples.
    let a = MethodKey::new("A\0B", "C", "D");
    let b = MethodKey::new("A", "B\0C", "D");
    assert_ne!(a, b);
    assert_ne!(a.as_str(), b.as_str());

    let simple = MethodKey::new("Lfoo;", "bar", "(I)V");
    assert_eq!(simple, MethodKey::new("Lfoo;", "bar", "(I)V"));
    assert_ne!(simple, MethodKey::new("Lfoo;", "bar", "(II)V"));

    let mut cache: MethodResolutionCache<u32> = MethodResolutionCache::new(4);
    cache.put("A\0B", "C", "D", 1);
    cache.put("A", "B\0C", "D", 2);
    assert_eq!(cache.get("A\0B", "C", "D"), Some(&1));
    assert_eq!(cache.get("A", "B\0C", "D"), Some(&2));

    // Pre-built keys address the same entries as the string API.
    assert_eq!(cache.get_key(&MethodKey::new("A\0B", "C", "D")), Some(&1));
    cache.put_key(MethodKey::new("LX;", "m", "()Z"), 9);
    assert_eq!(cache.get("LX;", "m", "()Z"), Some(&9));
}

#[test]
fn method_cache_stores_negative_results_as_hits() {
    let mut cache: MethodResolutionCache<Option<(usize, u32)>> = MethodResolutionCache::new(4);
    // Not looked up yet: a miss.
    assert_eq!(cache.get("Lmissing;", "nope", "()V"), None);
    assert_eq!(cache.stats().misses, 1);
    assert_eq!(cache.stats().hits, 0);

    // Cache a negative result (method not found).
    assert_eq!(cache.put("Lmissing;", "nope", "()V", None), None);
    // The cached None is now a hit, distinct from an uncached lookup.
    assert_eq!(cache.get("Lmissing;", "nope", "()V"), Some(&None));
    assert_eq!(cache.stats().hits, 1);
    assert_eq!(cache.stats().misses, 1);

    // A positive result replaces the negative one in place.
    assert_eq!(cache.put("Lmissing;", "nope", "()V", Some((7, 42))), None);
    assert_eq!(cache.get("Lmissing;", "nope", "()V"), Some(&Some((7, 42))));
    assert_eq!(cache.stats().hits, 2);
    assert_eq!(cache.len(), 1);
}

#[test]
fn method_cache_capacity_zero() {
    let mut cache: MethodResolutionCache<u32> = MethodResolutionCache::new(0);
    assert_eq!(cache.put("LA;", "a", "()V", 1), Some(1));
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.get("LA;", "a", "()V"), None);
    assert!(!cache.contains("LA;", "a", "()V"));
    let stats = cache.stats();
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.evictions, 1);
    assert_eq!(stats.capacity, 0);
}

#[test]
fn resource_cache_basic_flow() {
    let mut cache: ResourceCache<String> = ResourceCache::new(2);
    assert_eq!(cache.get(0x7f03_0001), None);
    assert_eq!(cache.put(0x7f03_0001, "hello".to_string()), None);
    assert_eq!(cache.put(0x7f03_0002, "world".to_string()), None);
    assert_eq!(cache.peek(0x7f03_0001), Some(&"hello".to_string()));
    assert_eq!(cache.get(0x7f03_0001), Some(&"hello".to_string()));

    // "hello" was just hit, so the id 0x7f03_0002 value is evicted first.
    assert_eq!(
        cache.put(0x7f03_0003, "new".to_string()),
        Some("world".to_string())
    );
    assert_eq!(cache.len(), 2);
    assert!(!cache.contains(0x7f03_0002));
    assert!(cache.contains(0x7f03_0001));
    assert!(cache.contains(0x7f03_0003));

    let stats = cache.stats();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.evictions, 1);
    assert_eq!(stats.capacity, 2);
    assert!((stats.hit_rate() - 0.5).abs() < 1e-12);

    assert_eq!(cache.remove(0x7f03_0001), Some("hello".to_string()));
    assert_eq!(cache.remove(0x7f03_0001), None);
    assert_eq!(cache.stats().evictions, 1);
    assert_eq!(cache.resize(1), 0);
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.resize(4), 0);
    cache.clear();
    assert!(cache.is_empty());
    assert_eq!(cache.stats().hits, 1);
    cache.reset_stats();
    assert_eq!(cache.stats().hits, 0);
}

#[test]
fn resource_cache_capacity_zero() {
    let mut cache: ResourceCache<u32> = ResourceCache::new(0);
    assert_eq!(cache.put(7, 70), Some(70));
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.get(7), None);
    assert_eq!(cache.peek(7), None);
    let stats = cache.stats();
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.evictions, 1);
    assert_eq!(stats.capacity, 0);
}

#[test]
fn slru_capacity_zero_stores_nothing() {
    let mut cache: Slru<u32, u32> = Slru::new(0);
    assert_eq!(cache.capacity(), 0);
    assert_eq!(cache.put(1, 10), Some((1, 10)));
    assert_eq!(cache.len(), 0);
    assert_eq!(cache.get(&1), None);
    assert_eq!(cache.peek(&1), None);
    assert!(!cache.contains(&1));
    let stats = cache.stats();
    assert_eq!(stats.hits, 0);
    assert_eq!(stats.misses, 1);
    assert_eq!(stats.evictions, 1);
    assert_eq!(stats.len, 0);
    assert_eq!(stats.capacity, 0);
    assert_eq!(cache.probation_len(), 0);
    assert_eq!(cache.protected_len(), 0);
}

#[test]
fn slru_probation_evicts_before_protected() {
    // capacity 10 -> probation 2, protected 8
    let mut cache: Slru<u32, u32> = Slru::new(10);
    assert_eq!(cache.capacity(), 10);
    cache.put(1, 10);
    cache.put(2, 20);
    assert_eq!(cache.probation_len(), 2);
    assert_eq!(cache.protected_len(), 0);

    // Second access promotes both entries into the protected generation.
    assert_eq!(cache.get(&1), Some(&10));
    assert_eq!(cache.get(&2), Some(&20));
    assert_eq!(cache.probation_len(), 0);
    assert_eq!(cache.protected_len(), 2);
    assert_eq!(cache.promotions(), 2);

    // Fill probation and overflow it: probation entries go first.
    cache.put(3, 30);
    cache.put(4, 40);
    assert_eq!(cache.put(5, 50), Some((3, 30)));
    assert!(!cache.contains(&3));
    assert!(cache.contains(&4));
    assert_eq!(cache.len(), 4);

    // Protected entries survive the probation churn.
    assert_eq!(cache.get(&1), Some(&10));
    assert_eq!(cache.get(&2), Some(&20));
    assert_eq!(cache.stats().evictions, 1);
}

#[test]
fn slru_promotion_demotion_cycle() {
    // capacity 5 -> probation 1, protected 4
    let mut cache: Slru<u32, u32> = Slru::new(5);
    for id in 1..=4u32 {
        cache.put(id, id * 10);
        assert_eq!(cache.get(&id), Some(&(id * 10)));
    }
    assert_eq!(cache.protected_len(), 4);
    assert_eq!(cache.probation_len(), 0);
    assert_eq!(cache.stats().evictions, 0);

    // Filling probation with a new id then hitting it promotes it and demotes
    // the least-recently-used protected entry (1) back to probation.
    cache.put(5, 50);
    assert_eq!(cache.get(&5), Some(&50));
    assert_eq!(cache.protected_len(), 4);
    assert_eq!(cache.probation_len(), 1);
    assert_eq!(cache.demotions(), 1);
    assert_eq!(cache.stats().evictions, 0);
    assert!(cache.contains(&1));
    assert!(cache.contains(&5));
    assert_eq!(cache.len(), 5);

    // Hitting the demoted entry promotes it again and demotes 2.
    assert_eq!(cache.get(&1), Some(&10));
    assert_eq!(cache.demotions(), 2);
    assert_eq!(cache.stats().evictions, 0);
    assert_eq!(cache.protected_len(), 4);
    assert_eq!(cache.probation_len(), 1);
    assert!(cache.contains(&2));
    assert_eq!(cache.promotions(), 6);
    assert!(!cache.contains(&6));
}

#[test]
fn slru_capacity_one_behaves_like_single_slot_lru() {
    // capacity 1 -> probation 1, protected 0
    let mut cache: Slru<u32, u32> = Slru::new(1);
    assert_eq!(cache.put(1, 10), None);
    assert_eq!(cache.get(&1), Some(&10));
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.put(2, 20), Some((1, 10)));
    assert!(!cache.contains(&1));
    assert!(cache.contains(&2));
    assert_eq!(cache.get(&2), Some(&20));
    let stats = cache.stats();
    assert_eq!(stats.hits, 2);
    assert_eq!(stats.misses, 0);
    assert_eq!(stats.evictions, 1);
}

#[test]
fn slru_stats_remove_clear_and_resize() {
    let mut cache: Slru<u32, u32> = Slru::new(10);
    cache.put(1, 10);
    let _ = cache.get(&1); // hit, promote
    let _ = cache.get(&99); // miss
    assert_eq!(cache.remove(&1), Some(10));
    assert_eq!(cache.remove(&1), None);
    assert!(!cache.contains(&1));
    assert_eq!(cache.stats().evictions, 0);

    cache.put(2, 20);
    cache.put(3, 30);
    cache.clear();
    assert!(cache.is_empty());
    let stats = cache.stats();
    assert_eq!(stats.hits, 1);
    assert_eq!(stats.misses, 1);
    cache.reset_stats();
    assert_eq!(cache.stats(), CacheStats {
        hits: 0,
        misses: 0,
        evictions: 0,
        len: 0,
        capacity: 10
    });
    // Promotion/demotion history is a lifetime counter.
    assert_eq!(cache.promotions(), 1);

    // Resize: promote four entries into protected, then shrink to 3
    // (probation 1, protected 2): the two least-recently-used protected
    // entries are demoted, the second demotion evicts the first one.
    for id in 1..=4u32 {
        cache.put(id, id * 10);
        assert_eq!(cache.get(&id), Some(&(id * 10)));
    }
    assert_eq!(cache.protected_len(), 4);
    assert_eq!(cache.len(), 4);
    cache.reset_stats();

    assert_eq!(cache.resize(3), 1);
    assert_eq!(cache.capacity(), 3);
    assert_eq!(cache.len(), 3);
    assert_eq!(cache.protected_len(), 2);
    assert_eq!(cache.probation_len(), 1);
    assert_eq!(cache.stats().evictions, 1);
    assert!(cache.contains(&4));
    assert!(cache.contains(&3));
    assert!(cache.contains(&2));
    assert!(!cache.contains(&1));
    assert!(cache.demotions() >= 2);

    // Shrinking to zero drops everything.
    assert_eq!(cache.resize(0), 3);
    assert!(cache.is_empty());
    assert_eq!(cache.capacity(), 0);
}

#[test]
fn slru_matches_reference_model_for_eviction_and_stats() {
    // Reference: probation is a naive LRU with one slot, protected is an
    // unbounded-then-trimmed recency list. Capacity fixed at 4 -> probation 1,
    // protected 3.
    const CAP: usize = 4;
    const PROBATION: usize = 1;
    let mut cache: Slru<u32, u32> = Slru::new(CAP);
    let mut probation: Vec<(u32, u32)> = Vec::new();
    let mut protected: Vec<(u32, u32)> = Vec::new();
    let mut hits = 0u64;
    let mut misses = 0u64;
    let mut evictions = 0u64;

    let mut state: u64 = 0x243f_6a88_85a3_08d3;
    let mut next = || {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (state >> 33) as u32
    };

    for step in 0..2000u32 {
        let key = next() % 7;
        if next() & 1 == 0 {
            let expected = if let Some(pos) = protected.iter().position(|(k, _)| *k == key) {
                let entry = protected.remove(pos);
                let v = entry.1;
                protected.push(entry);
                hits += 1;
                Some(v)
            } else if let Some(pos) = probation.iter().position(|(k, _)| *k == key) {
                let entry = probation.remove(pos);
                let v = entry.1;
                protected.push(entry);
                while protected.len() > CAP - PROBATION {
                    let demoted = protected.remove(0);
                    if probation.len() >= PROBATION {
                        probation.remove(0);
                        evictions += 1;
                    }
                    probation.push(demoted);
                }
                hits += 1;
                Some(v)
            } else {
                misses += 1;
                None
            };
            assert_eq!(cache.get(&key).copied(), expected, "get at step {step}");
        } else {
            let value = next();
            let expected = if protected.iter().any(|(k, _)| *k == key) {
                let pos = protected.iter().position(|(k, _)| *k == key).unwrap();
                let mut entry = protected.remove(pos);
                entry.1 = value;
                protected.push(entry);
                None
            } else if probation.iter().any(|(k, _)| *k == key) {
                let pos = probation.iter().position(|(k, _)| *k == key).unwrap();
                let mut entry = probation.remove(pos);
                entry.1 = value;
                probation.push(entry);
                None
            } else {
                let victim = if probation.len() >= PROBATION {
                    evictions += 1;
                    Some(probation.remove(0))
                } else {
                    None
                };
                probation.push((key, value));
                victim
            };
            assert_eq!(cache.put(key, value), expected, "put at step {step}");
        }
        assert_eq!(cache.probation_len(), probation.len(), "probation len at step {step}");
        assert_eq!(cache.protected_len(), protected.len(), "protected len at step {step}");
        assert_eq!(cache.len(), probation.len() + protected.len());
        assert!(cache.len() <= CAP);
        let stats = cache.stats();
        assert_eq!(stats.hits, hits, "hits at step {step}");
        assert_eq!(stats.misses, misses, "misses at step {step}");
        assert_eq!(stats.evictions, evictions, "evictions at step {step}");
    }
}
