package java.util;

public class LinkedHashMap<K, V> extends AbstractMap<K, V> implements Map<K, V> {
    private static class LinkedEntry<K, V> implements Map.Entry<K, V> {
        final K key;
        V value;
        LinkedEntry<K, V> before;
        LinkedEntry<K, V> after;

        LinkedEntry(K key, V value) {
            this.key = key;
            this.value = value;
        }

        public K getKey() {
            return key;
        }

        public V getValue() {
            return value;
        }

        public V setValue(V newValue) {
            V old = value;
            value = newValue;
            return old;
        }

        public boolean equals(Object o) {
            if (!(o instanceof Map.Entry)) {
                return false;
            }
            Map.Entry<?, ?> e = (Map.Entry<?, ?>) o;
            return (key == null ? e.getKey() == null : key.equals(e.getKey()))
                    && (value == null ? e.getValue() == null : value.equals(e.getValue()));
        }

        public int hashCode() {
            return (key == null ? 0 : key.hashCode()) ^ (value == null ? 0 : value.hashCode());
        }

        public String toString() {
            return key + "=" + value;
        }
    }

    private final HashMap<K, LinkedEntry<K, V>> index = new HashMap<K, LinkedEntry<K, V>>();
    private LinkedEntry<K, V> head;
    private LinkedEntry<K, V> tail;
    private int size;
    private final boolean accessOrder;

    public LinkedHashMap() {
        this.accessOrder = false;
    }

    public LinkedHashMap(int initialCapacity) {
        this.accessOrder = false;
    }

    public LinkedHashMap(int initialCapacity, float loadFactor) {
        this.accessOrder = false;
    }

    public LinkedHashMap(int initialCapacity, float loadFactor, boolean accessOrder) {
        this.accessOrder = accessOrder;
    }

    public LinkedHashMap(Map<? extends K, ? extends V> m) {
        this.accessOrder = false;
        putAll(m);
    }

    protected boolean removeEldestEntry(Map.Entry<K, V> eldest) {
        return false;
    }

    private void linkLast(LinkedEntry<K, V> e) {
        if (tail == null) {
            head = e;
            tail = e;
        } else {
            e.before = tail;
            tail.after = e;
            tail = e;
        }
    }

    private void unlink(LinkedEntry<K, V> e) {
        if (e.before == null) {
            head = e.after;
        } else {
            e.before.after = e.after;
        }
        if (e.after == null) {
            tail = e.before;
        } else {
            e.after.before = e.before;
        }
        e.before = null;
        e.after = null;
    }

    private void moveToEnd(LinkedEntry<K, V> e) {
        if (e == tail) {
            return;
        }
        if (e.before == null) {
            head = e.after;
        } else {
            e.before.after = e.after;
        }
        if (e.after != null) {
            e.after.before = e.before;
        }
        e.before = tail;
        e.after = null;
        if (tail != null) {
            tail.after = e;
        }
        tail = e;
        if (head == null) {
            head = e;
        }
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    public boolean containsKey(Object key) {
        return index.containsKey(key);
    }

    public boolean containsValue(Object value) {
        for (LinkedEntry<K, V> e = head; e != null; e = e.after) {
            Object v = e.value;
            if (value == null ? v == null : value.equals(v)) {
                return true;
            }
        }
        return false;
    }

    public V get(Object key) {
        LinkedEntry<K, V> e = index.get(key);
        if (e == null) {
            return null;
        }
        if (accessOrder) {
            moveToEnd(e);
        }
        return e.value;
    }

    public V put(K key, V value) {
        LinkedEntry<K, V> e = index.get(key);
        if (e != null) {
            V old = e.value;
            e.value = value;
            if (accessOrder) {
                moveToEnd(e);
            }
            return old;
        }
        e = new LinkedEntry<K, V>(key, value);
        index.put(key, e);
        linkLast(e);
        size++;
        if (removeEldestEntry(head)) {
            remove(head.key);
        }
        return null;
    }

    public void putAll(Map<? extends K, ? extends V> m) {
        for (Map.Entry<? extends K, ? extends V> e : m.entrySet()) {
            put(e.getKey(), e.getValue());
        }
    }

    public V remove(Object key) {
        LinkedEntry<K, V> e = index.remove(key);
        if (e == null) {
            return null;
        }
        unlink(e);
        size--;
        return e.value;
    }

    public void clear() {
        index.clear();
        head = null;
        tail = null;
        size = 0;
    }

    public V getOrDefault(Object key, V defaultValue) {
        LinkedEntry<K, V> e = index.get(key);
        return e == null ? defaultValue : e.value;
    }

    public V putIfAbsent(K key, V value) {
        LinkedEntry<K, V> e = index.get(key);
        if (e != null) {
            return e.value;
        }
        put(key, value);
        return null;
    }

    public boolean remove(Object key, Object value) {
        LinkedEntry<K, V> e = index.get(key);
        if (e == null) {
            return false;
        }
        Object cur = e.value;
        if (cur == null ? value != null : !cur.equals(value)) {
            return false;
        }
        remove(key);
        return true;
    }

    public boolean replace(K key, V oldValue, V newValue) {
        LinkedEntry<K, V> e = index.get(key);
        if (e == null) {
            return false;
        }
        Object cur = e.value;
        if (cur == null ? oldValue != null : !cur.equals(oldValue)) {
            return false;
        }
        e.value = newValue;
        return true;
    }

    public V replace(K key, V value) {
        LinkedEntry<K, V> e = index.get(key);
        if (e == null) {
            return null;
        }
        V old = e.value;
        e.value = value;
        return old;
    }

    public void forEach(java.util.function.BiConsumer<? super K, ? super V> action) {
        for (LinkedEntry<K, V> e = head; e != null; e = e.after) {
            action.accept(e.key, e.value);
        }
    }

    public Set<K> keySet() {
        return new LinkedKeySet();
    }

    public Collection<V> values() {
        return new LinkedValues();
    }

    public Set<Map.Entry<K, V>> entrySet() {
        return new LinkedEntrySet();
    }

    public Object clone() {
        LinkedHashMap<K, V> copy = new LinkedHashMap<K, V>();
        copy.putAll(this);
        return copy;
    }

    private class LinkedIterator implements Iterator<LinkedEntry<K, V>> {
        private LinkedEntry<K, V> next = head;
        private LinkedEntry<K, V> last;
        private K lastKey;
        private boolean hasLast;

        public boolean hasNext() {
            return next != null;
        }

        public LinkedEntry<K, V> next() {
            if (next == null) {
                throw new NoSuchElementException();
            }
            LinkedEntry<K, V> e = next;
            next = next.after;
            last = e;
            lastKey = e.key;
            hasLast = true;
            return e;
        }

        public void remove() {
            if (!hasLast) {
                throw new IllegalStateException();
            }
            hasLast = false;
            if (next == last) {
                next = last.after;
            }
            LinkedHashMap.this.remove(lastKey);
            last = null;
        }
    }

    private class LinkedKeySet extends AbstractSet<K> {
        public int size() {
            return LinkedHashMap.this.size;
        }

        public Iterator<K> iterator() {
            return new Iterator<K>() {
                private final LinkedIterator it = new LinkedIterator();

                public boolean hasNext() {
                    return it.hasNext();
                }

                public K next() {
                    return it.next().key;
                }

                public void remove() {
                    it.remove();
                }
            };
        }

        public boolean contains(Object o) {
            return LinkedHashMap.this.containsKey(o);
        }

        public boolean remove(Object o) {
            return LinkedHashMap.this.remove(o) != null;
        }

        public void clear() {
            LinkedHashMap.this.clear();
        }
    }

    private class LinkedValues extends AbstractCollection<V> {
        public int size() {
            return LinkedHashMap.this.size;
        }

        public Iterator<V> iterator() {
            return new Iterator<V>() {
                private final LinkedIterator it = new LinkedIterator();

                public boolean hasNext() {
                    return it.hasNext();
                }

                public V next() {
                    return it.next().value;
                }

                public void remove() {
                    it.remove();
                }
            };
        }

        public void clear() {
            LinkedHashMap.this.clear();
        }
    }

    private class LinkedEntrySet extends AbstractSet<Map.Entry<K, V>> {
        public int size() {
            return LinkedHashMap.this.size;
        }

        public Iterator<Map.Entry<K, V>> iterator() {
            return new Iterator<Map.Entry<K, V>>() {
                private final LinkedIterator it = new LinkedIterator();

                public boolean hasNext() {
                    return it.hasNext();
                }

                public Map.Entry<K, V> next() {
                    return it.next();
                }

                public void remove() {
                    it.remove();
                }
            };
        }

        public boolean contains(Object o) {
            if (!(o instanceof Map.Entry)) {
                return false;
            }
            Map.Entry<?, ?> entry = (Map.Entry<?, ?>) o;
            LinkedEntry<K, V> e = LinkedHashMap.this.index.get(entry.getKey());
            if (e == null) {
                return false;
            }
            Object v = e.value;
            Object other = entry.getValue();
            return v == null ? other == null : v.equals(other);
        }

        public boolean remove(Object o) {
            if (!(o instanceof Map.Entry)) {
                return false;
            }
            Map.Entry<?, ?> entry = (Map.Entry<?, ?>) o;
            Object key = entry.getKey();
            LinkedEntry<K, V> e = LinkedHashMap.this.index.get(key);
            if (e == null) {
                return false;
            }
            Object v = e.value;
            Object other = entry.getValue();
            if (!(v == null ? other == null : v.equals(other))) {
                return false;
            }
            LinkedHashMap.this.remove(key);
            return true;
        }

        public void clear() {
            LinkedHashMap.this.clear();
        }
    }
}
