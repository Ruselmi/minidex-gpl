// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded caches for runtime lookups (M7.7).
//!
//! Dependency-free, single-threaded (`std` only). Every cache is bounded by an
//! entry capacity and keeps exact counters for hits, misses and evictions.
//!
//! - [`Lru`]: generic bounded least-recently-used map with O(1) `get`/`put`.
//! - [`Slru`]: two-generation segmented LRU (probation + protected) for
//!   workloads where a scan of one-off lookups must not flush hot entries.
//! - [`MethodResolutionCache`]: string-keyed wrapper for method lookups.
//! - [`ResourceCache`]: `u32` resource-id keyed wrapper.
//!
//! Lookups that update recency (`get`) take `&mut self`; read-only probes
//! (`peek`, `contains`) take `&self` and never touch recency or stats.

use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;

/// Lookup and eviction counters shared by all caches in this module.
///
/// `hits`/`misses` count `get` calls only (not `peek`/`contains`).
/// `evictions` counts entries dropped automatically because a cache was at
/// capacity (by `put`, `resize` or a demotion inside [`Slru`]); explicit
/// removals (`remove`, `pop_lru`, `clear`) do not count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub evictions: u64,
    pub len: usize,
    pub capacity: usize,
}

impl CacheStats {
    /// Total number of `get` calls recorded.
    pub fn lookups(&self) -> u64 {
        self.hits + self.misses
    }

    /// Fraction of `get` calls that hit, or `0.0` when there were none.
    pub fn hit_rate(&self) -> f64 {
        let lookups = self.lookups();
        if lookups == 0 {
            0.0
        } else {
            self.hits as f64 / lookups as f64
        }
    }
}

/// Bounded LRU map from `K` to `V`.
///
/// Recency order is an index-linked list over a slab of nodes (MRU at the
/// head, LRU at the tail) plus a `HashMap<K, usize>` index, so `get`, `put`,
/// `remove` and eviction are O(1) and no key is cloned on a lookup.
///
/// `put` requires `K: Clone` so the key can be held both by the node and by
/// the lookup index.
pub struct Lru<K, V> {
    map: HashMap<K, usize>,
    nodes: Vec<Option<Node<K, V>>>,
    free: Vec<usize>,
    head: Option<usize>,
    tail: Option<usize>,
    capacity: usize,
    hits: u64,
    misses: u64,
    evictions: u64,
}

struct Node<K, V> {
    key: K,
    value: V,
    /// Toward the MRU head.
    prev: Option<usize>,
    /// Toward the LRU tail.
    next: Option<usize>,
}

impl<K: Eq + Hash, V> Lru<K, V> {
    /// Creates an empty cache that holds at most `capacity` entries.
    /// A capacity of zero is valid: nothing is stored and every `put` is
    /// immediately evicted (returned to the caller).
    pub fn new(capacity: usize) -> Self {
        Lru {
            map: HashMap::new(),
            nodes: Vec::new(),
            free: Vec::new(),
            head: None,
            tail: None,
            capacity,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    /// Number of cached entries.
    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Maximum number of entries the cache may hold.
    pub fn capacity(&self) -> usize {
        self.capacity
    }

    /// Looks up `key`, records a hit or miss, and promotes a hit to MRU.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        let idx = match self.map.get(key) {
            Some(&idx) => idx,
            None => {
                self.misses += 1;
                return None;
            }
        };
        self.hits += 1;
        self.detach(idx);
        self.push_front(idx);
        Some(&self.nodes[idx].as_ref().expect("live node").value)
    }

    /// Looks up `key` without changing recency or stats.
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.map
            .get(key)
            .map(|&idx| &self.nodes[idx].as_ref().expect("live node").value)
    }

    /// Whether `key` is cached, without changing recency or stats.
    pub fn contains(&self, key: &K) -> bool {
        self.map.contains_key(key)
    }

    /// Iterates over `(key, value)` pairs from least- to most-recently-used.
    pub fn iter(&self) -> LruIter<'_, K, V> {
        LruIter {
            nodes: &self.nodes,
            next: self.tail,
        }
    }

    /// Removes `key` and returns its value. Does not affect eviction stats.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        self.remove_entry(key).map(|(_, value)| value)
    }

    /// Removes `key` and returns the stored key and value.
    pub fn remove_entry(&mut self, key: &K) -> Option<(K, V)> {
        let idx = *self.map.get(key)?;
        Some(self.remove_index(idx))
    }

    /// Removes and returns the least-recently-used entry, if any. Explicit
    /// removal: does not increment `evictions`.
    pub fn pop_lru(&mut self) -> Option<(K, V)> {
        let tail = self.tail?;
        Some(self.remove_index(tail))
    }

    /// Removes and returns the most-recently-used entry, if any. Explicit
    /// removal: does not increment `evictions`.
    pub fn pop_mru(&mut self) -> Option<(K, V)> {
        let head = self.head?;
        Some(self.remove_index(head))
    }

    /// Drops every entry. Recorded stats are kept; use [`Lru::reset_stats`]
    /// to clear them.
    pub fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free.clear();
        self.head = None;
        self.tail = None;
    }

    /// Changes the entry capacity and evicts least-recently-used entries
    /// until the cache fits. Returns how many entries were evicted; each is
    /// counted in `evictions`.
    pub fn resize(&mut self, capacity: usize) -> usize {
        self.capacity = capacity;
        let mut evicted = 0;
        while self.map.len() > self.capacity {
            match self.tail {
                Some(tail) => {
                    self.remove_index(tail);
                    self.evictions += 1;
                    evicted += 1;
                }
                None => break,
            }
        }
        evicted
    }

    /// Resets hit, miss and eviction counters to zero. Contents are kept.
    pub fn reset_stats(&mut self) {
        self.hits = 0;
        self.misses = 0;
        self.evictions = 0;
    }

    /// Snapshot of the cache counters and occupancy.
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            len: self.len(),
            capacity: self.capacity,
        }
    }

    /// Unlinks the node at `idx` from the recency list.
    fn detach(&mut self, idx: usize) {
        let node = self.nodes[idx].as_ref().expect("live node");
        let prev = node.prev;
        let next = node.next;
        match prev {
            Some(prev) => self.nodes[prev].as_mut().expect("live node").next = next,
            None => self.head = next,
        }
        match next {
            Some(next) => self.nodes[next].as_mut().expect("live node").prev = prev,
            None => self.tail = prev,
        }
        let node = self.nodes[idx].as_mut().expect("live node");
        node.prev = None;
        node.next = None;
    }

    /// Links the detached node at `idx` in front of the current head.
    fn push_front(&mut self, idx: usize) {
        let old_head = self.head;
        {
            let node = self.nodes[idx].as_mut().expect("live node");
            node.prev = None;
            node.next = old_head;
        }
        match old_head {
            Some(head) => self.nodes[head].as_mut().expect("live node").prev = Some(idx),
            None => self.tail = Some(idx),
        }
        self.head = Some(idx);
    }

    /// Unlinks and removes the node at `idx`, returning it and recycling the
    /// slab slot.
    fn remove_index(&mut self, idx: usize) -> (K, V) {
        self.detach(idx);
        let node = self.nodes[idx].take().expect("live node");
        self.map.remove(&node.key);
        self.free.push(idx);
        (node.key, node.value)
    }
}

impl<K: Eq + Hash + Clone, V> Lru<K, V> {
    /// Inserts or updates `key`, making it the most-recently-used entry.
    ///
    /// Returns the entry evicted to make room as `Some((key, value))`, or
    /// `None` when the put did not evict anything (updated an existing key or
    /// had free capacity). With capacity zero the inserted pair itself is
    /// returned and counted as an eviction.
    pub fn put(&mut self, key: K, value: V) -> Option<(K, V)> {
        if let Some(&idx) = self.map.get(&key) {
            self.nodes[idx].as_mut().expect("live node").value = value;
            self.detach(idx);
            self.push_front(idx);
            return None;
        }
        if self.capacity == 0 {
            self.evictions += 1;
            return Some((key, value));
        }
        let mut evicted = None;
        if self.map.len() >= self.capacity {
            if let Some(tail) = self.tail {
                evicted = Some(self.remove_index(tail));
                self.evictions += 1;
            }
        }
        let idx = match self.free.pop() {
            Some(idx) => idx,
            None => {
                self.nodes.push(None);
                self.nodes.len() - 1
            }
        };
        let node = Node {
            key,
            value,
            prev: None,
            next: None,
        };
        self.map.insert(node.key.clone(), idx);
        self.nodes[idx] = Some(node);
        self.push_front(idx);
        evicted
    }
}

impl<K: Eq + Hash + fmt::Debug, V: fmt::Debug> fmt::Debug for Lru<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Lru")
            .field("capacity", &self.capacity)
            .field("entries", &self.iter().collect::<Vec<_>>())
            .field("stats", &self.stats())
            .finish()
    }
}

/// Iterator over an [`Lru`] in least- to most-recently-used order.
pub struct LruIter<'a, K, V> {
    nodes: &'a [Option<Node<K, V>>],
    next: Option<usize>,
}

impl<'a, K, V> Iterator for LruIter<'a, K, V> {
    type Item = (&'a K, &'a V);

    fn next(&mut self) -> Option<Self::Item> {
        let idx = self.next?;
        let node = self.nodes[idx].as_ref()?;
        self.next = node.prev;
        Some((&node.key, &node.value))
    }
}

/// Segmented LRU with a probation and a protected generation.
///
/// New entries enter the probation generation. A hit on a probation entry
/// promotes it to the protected generation; a hit on a protected entry only
/// refreshes its recency. Probation holds about 20% of the total capacity (at
/// least one entry whenever capacity is non-zero) and protected holds the
/// rest. Evictions happen in probation first, so a scan of one-off lookups
/// cannot flush entries that have already been hit twice.
pub struct Slru<K, V> {
    probation: Lru<K, V>,
    protected: Lru<K, V>,
    probation_cap: usize,
    protected_cap: usize,
    hits: u64,
    misses: u64,
    evictions: u64,
    promotions: u64,
    demotions: u64,
}

/// Splits a total capacity into `(probation, protected)`.
fn split_capacity(capacity: usize) -> (usize, usize) {
    let probation = if capacity == 0 {
        0
    } else {
        (capacity + 4) / 5
    };
    (probation, capacity - probation)
}

impl<K: Eq + Hash + Clone, V> Slru<K, V> {
    /// Creates an empty segmented cache bounded to `capacity` total entries.
    pub fn new(capacity: usize) -> Self {
        let (probation_cap, protected_cap) = split_capacity(capacity);
        Slru {
            probation: Lru::new(probation_cap),
            protected: Lru::new(protected_cap),
            probation_cap,
            protected_cap,
            hits: 0,
            misses: 0,
            evictions: 0,
            promotions: 0,
            demotions: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.probation.len() + self.protected.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn capacity(&self) -> usize {
        self.probation_cap + self.protected_cap
    }

    /// Number of entries currently in the probation generation.
    pub fn probation_len(&self) -> usize {
        self.probation.len()
    }

    /// Number of entries currently in the protected generation.
    pub fn protected_len(&self) -> usize {
        self.protected.len()
    }

    /// Looks up `key`, records a hit or miss, promotes a probation hit to the
    /// protected generation and refreshes the recency of a protected hit.
    pub fn get(&mut self, key: &K) -> Option<&V> {
        if self.protected.contains(key) {
            self.hits += 1;
            return self.protected.get(key);
        }
        if self.probation.contains(key) {
            self.hits += 1;
            let (entry_key, entry_value) = self
                .probation
                .remove_entry(key)
                .expect("checked in probation");
            self.promotions += 1;
            self.insert_protected(entry_key, entry_value);
            if let Some(value) = self.protected.peek(key) {
                return Some(value);
            }
            return self.probation.peek(key);
        }
        self.misses += 1;
        None
    }

    /// Looks up `key` without changing recency, promotions or stats.
    pub fn peek(&self, key: &K) -> Option<&V> {
        self.protected
            .peek(key)
            .or_else(|| self.probation.peek(key))
    }

    /// Whether `key` is cached, without changing recency or stats.
    pub fn contains(&self, key: &K) -> bool {
        self.protected.contains(key) || self.probation.contains(key)
    }

    /// Removes `key` from either generation. Explicit removal: does not
    /// increment `evictions`.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        if let Some((_, value)) = self.protected.remove_entry(key) {
            return Some(value);
        }
        self.probation.remove(key)
    }

    /// Drops every entry. Recorded stats are kept.
    pub fn clear(&mut self) {
        self.probation.clear();
        self.protected.clear();
    }

    /// Resets hit, miss and eviction counters to zero. Contents and the
    /// promotion/demotion counters are kept.
    pub fn reset_stats(&mut self) {
        self.hits = 0;
        self.misses = 0;
        self.evictions = 0;
    }

    /// Promotions from probation to protected since creation.
    pub fn promotions(&self) -> u64 {
        self.promotions
    }

    /// Demotions from protected back to probation, or out, since creation.
    pub fn demotions(&self) -> u64 {
        self.demotions
    }

    /// Snapshot of the cache counters and total occupancy.
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            hits: self.hits,
            misses: self.misses,
            evictions: self.evictions,
            len: self.len(),
            capacity: self.capacity(),
        }
    }

    fn insert_protected(&mut self, key: K, value: V) {
        if self.protected_cap == 0 {
            self.demote(key, value);
            return;
        }
        // The protected generation enforces its own capacity: when it is
        // full, `put` returns its least-recently-used entry for demotion.
        if let Some((key, value)) = self.protected.put(key, value) {
            self.demotions += 1;
            self.demote(key, value);
        }
    }

    fn demote(&mut self, key: K, value: V) {
        if self.probation_cap == 0 {
            self.evictions += 1;
            return;
        }
        if self.probation.len() >= self.probation_cap {
            if self.probation.pop_lru().is_some() {
                self.evictions += 1;
            }
        }
        self.probation.put(key, value);
    }

    fn evict_probation_if_full(&mut self) -> Option<(K, V)> {
        if self.probation.len() >= self.probation_cap {
            let evicted = self.probation.pop_lru();
            if evicted.is_some() {
                self.evictions += 1;
            }
            evicted
        } else {
            None
        }
    }
}

impl<K: Eq + Hash + Clone, V> Slru<K, V> {
    /// Inserts or updates `key`. New keys enter the probation generation; an
    /// existing key is updated in place within the generation that holds it
    /// and becomes that generation's most-recently-used entry. Returns the
    /// entry evicted from probation to make room, as `Some((key, value))`.
    pub fn put(&mut self, key: K, value: V) -> Option<(K, V)> {
        if self.protected.contains(&key) {
            self.protected.put(key, value);
            return None;
        }
        if self.probation.contains(&key) {
            self.probation.put(key, value);
            return None;
        }
        if self.capacity() == 0 {
            self.evictions += 1;
            return Some((key, value));
        }
        let evicted = self.evict_probation_if_full();
        self.probation.put(key, value);
        evicted
    }

    /// Changes the total capacity and re-splits the generations, evicting
    /// until the cache fits. Returns the number of entries evicted.
    pub fn resize(&mut self, capacity: usize) -> usize {
        let before = self.evictions;
        let (probation_cap, protected_cap) = split_capacity(capacity);
        self.probation_cap = probation_cap;
        self.protected_cap = protected_cap;
        while self.protected.len() > self.protected_cap {
            match self.protected.pop_lru() {
                Some((key, value)) => {
                    self.demotions += 1;
                    self.demote(key, value);
                }
                None => break,
            }
        }
        while self.probation.len() > self.probation_cap {
            match self.probation.pop_lru() {
                Some(_) => self.evictions += 1,
                None => break,
            }
        }
        self.protected.resize(self.protected_cap);
        self.probation.resize(self.probation_cap);
        (self.evictions - before) as usize
    }
}

impl<K: Eq + Hash + Clone + fmt::Debug, V: fmt::Debug> fmt::Debug for Slru<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slru")
            .field("capacity", &self.capacity())
            .field("probation", &self.probation)
            .field("protected", &self.protected)
            .field("stats", &self.stats())
            .finish()
    }
}

/// Key for a method resolution: `(class descriptor, method name, prototype)`.
///
/// The parts are length-prefixed so arbitrary strings in a part cannot collide
/// with another tuple.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MethodKey(String);

impl MethodKey {
    pub fn new(class: &str, name: &str, proto: &str) -> Self {
        let capacity = class.len() + name.len() + proto.len() + 24;
        let mut encoded = String::with_capacity(capacity);
        for part in [class, name, proto] {
            encoded.push_str(&part.len().to_string());
            encoded.push(':');
            encoded.push_str(part);
        }
        MethodKey(encoded)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Bounded cache for resolved methods, keyed by `(class, name, proto)`.
///
/// `V` is whatever the caller stores, typically an `Option<T>` so that
/// negative (not found) lookups are cached too: a cached `None` result is a
/// hit, distinct from a key that was never looked up.
pub struct MethodResolutionCache<V> {
    lru: Lru<MethodKey, V>,
}

impl<V> MethodResolutionCache<V> {
    pub fn new(capacity: usize) -> Self {
        MethodResolutionCache {
            lru: Lru::new(capacity),
        }
    }

    /// Looks up `(class, name, proto)`, recording a hit or miss.
    pub fn get(&mut self, class: &str, name: &str, proto: &str) -> Option<&V> {
        self.lru.get(&MethodKey::new(class, name, proto))
    }

    /// Looks up a pre-built key, recording a hit or miss.
    pub fn get_key(&mut self, key: &MethodKey) -> Option<&V> {
        self.lru.get(key)
    }

    /// Caches a value for `(class, name, proto)`. Returns the evicted value,
    /// if any.
    pub fn put(&mut self, class: &str, name: &str, proto: &str, value: V) -> Option<V> {
        self.lru
            .put(MethodKey::new(class, name, proto), value)
            .map(|(_, value)| value)
    }

    /// Caches a value for a pre-built key. Returns the evicted value, if any.
    pub fn put_key(&mut self, key: MethodKey, value: V) -> Option<V> {
        self.lru.put(key, value).map(|(_, value)| value)
    }

    /// Removes the entry for `(class, name, proto)`.
    pub fn remove(&mut self, class: &str, name: &str, proto: &str) -> Option<V> {
        self.lru.remove(&MethodKey::new(class, name, proto))
    }

    /// Whether `(class, name, proto)` is cached, without touching stats.
    pub fn contains(&self, class: &str, name: &str, proto: &str) -> bool {
        self.lru.contains(&MethodKey::new(class, name, proto))
    }

    pub fn len(&self) -> usize {
        self.lru.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lru.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.lru.capacity()
    }

    pub fn clear(&mut self) {
        self.lru.clear();
    }

    pub fn resize(&mut self, capacity: usize) -> usize {
        self.lru.resize(capacity)
    }

    pub fn reset_stats(&mut self) {
        self.lru.reset_stats();
    }

    pub fn stats(&self) -> CacheStats {
        self.lru.stats()
    }
}

/// Bounded cache keyed by resource id (`u32`) holding the parsed value.
pub struct ResourceCache<V> {
    lru: Lru<u32, V>,
}

impl<V> ResourceCache<V> {
    pub fn new(capacity: usize) -> Self {
        ResourceCache {
            lru: Lru::new(capacity),
        }
    }

    /// Looks up resource `id`, recording a hit or miss.
    pub fn get(&mut self, id: u32) -> Option<&V> {
        self.lru.get(&id)
    }

    /// Looks up resource `id` without changing recency or stats.
    pub fn peek(&self, id: u32) -> Option<&V> {
        self.lru.peek(&id)
    }

    /// Caches a value for resource `id`. Returns the evicted value, if any.
    pub fn put(&mut self, id: u32, value: V) -> Option<V> {
        self.lru.put(id, value).map(|(_, value)| value)
    }

    /// Removes resource `id`.
    pub fn remove(&mut self, id: u32) -> Option<V> {
        self.lru.remove(&id)
    }

    pub fn contains(&self, id: u32) -> bool {
        self.lru.contains(&id)
    }

    pub fn len(&self) -> usize {
        self.lru.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lru.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.lru.capacity()
    }

    pub fn clear(&mut self) {
        self.lru.clear();
    }

    pub fn resize(&mut self, capacity: usize) -> usize {
        self.lru.resize(capacity)
    }

    pub fn reset_stats(&mut self) {
        self.lru.reset_stats();
    }

    pub fn stats(&self) -> CacheStats {
        self.lru.stats()
    }
}
