package java.util;

public class HashMap<K, V> implements Map<K, V> {
    private static class Entry<K, V> implements Map.Entry<K, V> {
        final int hash;
        final K key;
        V value;
        Entry<K, V> next;

        Entry(int hash, K key, V value, Entry<K, V> next) {
            this.hash = hash;
            this.key = key;
            this.value = value;
            this.next = next;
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
    }

    private Entry<K, V>[] table;
    private int size;

    @SuppressWarnings("unchecked")
    public HashMap() {
        table = new Entry[16];
    }

    @SuppressWarnings("unchecked")
    public HashMap(int initialCapacity) {
        int cap = 16;
        while (cap < initialCapacity && cap > 0) {
            cap = cap << 1;
        }
        table = new Entry[cap];
    }

    public HashMap(Map<? extends K, ? extends V> m) {
        this();
        putAll(m);
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    private static int hashOf(Object key) {
        if (key == null) {
            return 0;
        }
        int h = key.hashCode();
        h = h ^ (h >>> 16);
        return h & 0x7fffffff;
    }

    private static boolean sameKey(Object a, Object b) {
        if (a == null) {
            return b == null;
        }
        return a.equals(b);
    }

    public boolean containsKey(Object key) {
        int h = hashOf(key);
        Entry<K, V> e = table[h & (table.length - 1)];
        while (e != null) {
            if (e.hash == h && sameKey(key, e.key)) {
                return true;
            }
            e = e.next;
        }
        return false;
    }

    @SuppressWarnings("unchecked")
    public V get(Object key) {
        int h = hashOf(key);
        Entry<K, V> e = table[h & (table.length - 1)];
        while (e != null) {
            if (e.hash == h && sameKey(key, e.key)) {
                return (V) e.value;
            }
            e = e.next;
        }
        return null;
    }

    @SuppressWarnings("unchecked")
    public V put(K key, V value) {
        int h = hashOf(key);
        int b = h & (table.length - 1);
        Entry<K, V> e = table[b];
        while (e != null) {
            if (e.hash == h && sameKey(key, e.key)) {
                V old = (V) e.value;
                e.value = value;
                return old;
            }
            e = e.next;
        }
        if (size + 1 > table.length * 3 / 4) {
            resize();
            b = h & (table.length - 1);
        }
        table[b] = new Entry<K, V>(h, key, value, table[b]);
        size++;
        return null;
    }

    public void putAll(Map<? extends K, ? extends V> m) {
        for (Map.Entry<? extends K, ? extends V> e : m.entrySet()) {
            put(e.getKey(), e.getValue());
        }
    }

    @SuppressWarnings("unchecked")
    private void resize() {
        Entry<K, V>[] old = table;
        Entry<K, V>[] next = new Entry[old.length * 2];
        for (int i = 0; i < old.length; i++) {
            Entry<K, V> e = old[i];
            while (e != null) {
                Entry<K, V> following = e.next;
                int b = e.hash & (next.length - 1);
                e.next = next[b];
                next[b] = e;
                e = following;
            }
        }
        table = next;
    }

    @SuppressWarnings("unchecked")
    public V remove(Object key) {
        int h = hashOf(key);
        int b = h & (table.length - 1);
        Entry<K, V> prev = null;
        Entry<K, V> e = table[b];
        while (e != null) {
            if (e.hash == h && sameKey(key, e.key)) {
                if (prev == null) {
                    table[b] = e.next;
                } else {
                    prev.next = e.next;
                }
                size--;
                return (V) e.value;
            }
            prev = e;
            e = e.next;
        }
        return null;
    }

    public void clear() {
        for (int i = 0; i < table.length; i++) {
            table[i] = null;
        }
        size = 0;
    }

    private static boolean sameValue(Object a, Object b) {
        if (a == null) {
            return b == null;
        }
        if (a instanceof Integer && b instanceof Integer) {
            return ((Integer) a).intValue() == ((Integer) b).intValue();
        }
        if (a instanceof Long && b instanceof Long) {
            return ((Long) a).longValue() == ((Long) b).longValue();
        }
        if (a instanceof Boolean && b instanceof Boolean) {
            return ((Boolean) a).booleanValue() == ((Boolean) b).booleanValue();
        }
        return a.equals(b);
    }

    public boolean containsValue(Object value) {
        for (int i = 0; i < table.length; i++) {
            Entry<K, V> e = table[i];
            while (e != null) {
                if (sameValue(e.value, value)) {
                    return true;
                }
                e = e.next;
            }
        }
        return false;
    }

    public Iterator<K> keyIterator() {
        return new KeyItr<K, V>(this);
    }

    public Set<K> keySet() {
        return new KeySet();
    }

    public Collection<V> values() {
        return new Values();
    }

    public Set<Map.Entry<K, V>> entrySet() {
        return new EntrySet();
    }

    public V getOrDefault(Object key, V defaultValue) {
        int h = hashOf(key);
        Entry<K, V> e = table[h & (table.length - 1)];
        while (e != null) {
            if (e.hash == h && sameKey(key, e.key)) {
                return e.value;
            }
            e = e.next;
        }
        return defaultValue;
    }

    public V putIfAbsent(K key, V value) {
        int h = hashOf(key);
        Entry<K, V> e = table[h & (table.length - 1)];
        while (e != null) {
            if (e.hash == h && sameKey(key, e.key)) {
                return e.value;
            }
            e = e.next;
        }
        put(key, value);
        return null;
    }

    public boolean remove(Object key, Object value) {
        V old = get(key);
        if (old == null ? value != null || !containsKey(key) : !sameValue(old, value)) {
            return false;
        }
        remove(key);
        return true;
    }

    public V replace(K key, V value) {
        V old = get(key);
        if (old != null || containsKey(key)) {
            put(key, value);
        }
        return old;
    }

    public boolean replace(K key, V oldValue, V newValue) {
        V old = get(key);
        if (old == null ? oldValue != null || !containsKey(key) : !sameValue(old, oldValue)) {
            return false;
        }
        put(key, newValue);
        return true;
    }

    public V computeIfAbsent(K key, java.util.function.Function<? super K, ? extends V> mappingFunction) {
        V old = get(key);
        if (old == null) {
            V created = mappingFunction.apply(key);
            if (created != null) {
                put(key, created);
                return created;
            }
        }
        return old;
    }

    public V computeIfPresent(K key, java.util.function.BiFunction<? super K, ? super V, ? extends V> remappingFunction) {
        V old = get(key);
        if (old != null) {
            V created = remappingFunction.apply(key, old);
            if (created != null) {
                put(key, created);
                return created;
            }
            remove(key);
        }
        return null;
    }

    public V compute(K key, java.util.function.BiFunction<? super K, ? super V, ? extends V> remappingFunction) {
        V old = get(key);
        V created = remappingFunction.apply(key, old);
        if (created == null) {
            if (old != null || containsKey(key)) {
                remove(key);
            }
            return null;
        }
        put(key, created);
        return created;
    }

    public V merge(K key, V value, java.util.function.BiFunction<? super V, ? super V, ? extends V> remappingFunction) {
        V old = get(key);
        V created = old == null ? value : remappingFunction.apply(old, value);
        if (created == null) {
            remove(key);
        } else {
            put(key, created);
        }
        return created;
    }

    public void forEach(java.util.function.BiConsumer<? super K, ? super V> action) {
        for (int i = 0; i < table.length; i++) {
            Entry<K, V> e = table[i];
            while (e != null) {
                action.accept(e.key, e.value);
                e = e.next;
            }
        }
    }

    @SuppressWarnings("unchecked")
    public Object clone() {
        HashMap<K, V> copy = new HashMap<K, V>(size * 2 + 1);
        copy.putAll(this);
        return copy;
    }

    public boolean equals(Object o) {
        if (o == this) {
            return true;
        }
        if (!(o instanceof Map)) {
            return false;
        }
        Map<?, ?> m = (Map<?, ?>) o;
        if (m.size() != size) {
            return false;
        }
        for (int i = 0; i < table.length; i++) {
            Entry<K, V> e = table[i];
            while (e != null) {
                if (!m.containsKey(e.key)) {
                    return false;
                }
                if (!sameValue(m.get(e.key), e.value)) {
                    return false;
                }
                e = e.next;
            }
        }
        return true;
    }

    public int hashCode() {
        int h = 0;
        for (int i = 0; i < table.length; i++) {
            Entry<K, V> e = table[i];
            while (e != null) {
                int kh = e.key == null ? 0 : e.key.hashCode();
                int vh = e.value == null ? 0 : e.value.hashCode();
                h += kh ^ vh;
                e = e.next;
            }
        }
        return h;
    }

    public String toString() {
        StringBuilder sb = new StringBuilder();
        sb.append('{');
        boolean first = true;
        for (int i = 0; i < table.length; i++) {
            Entry<K, V> e = table[i];
            while (e != null) {
                if (!first) {
                    sb.append(", ");
                }
                first = false;
                sb.append(String.valueOf(e.key));
                sb.append('=');
                sb.append(String.valueOf(e.value));
                e = e.next;
            }
        }
        sb.append('}');
        return sb.toString();
    }

    private static class KeyItr<K, V> implements Iterator<K> {
        private final HashMap<K, V> map;
        private int bucket;
        private Entry<K, V> node;

        KeyItr(HashMap<K, V> map) {
            this.map = map;
            advance();
        }

        private void advance() {
            while (node == null && bucket < map.table.length) {
                node = map.table[bucket];
                bucket++;
            }
        }

        public boolean hasNext() {
            return node != null;
        }

        private K lastKey;
        private boolean hasLast;

        public K next() {
            if (node == null) {
                throw new NoSuchElementException();
            }
            K key = node.key;
            lastKey = key;
            hasLast = true;
            node = node.next;
            advance();
            return key;
        }

        public void remove() {
            if (!hasLast) {
                throw new IllegalStateException();
            }
            hasLast = false;
            map.remove(lastKey);
        }
    }

    private static class EntryItr<K, V> implements Iterator<Map.Entry<K, V>> {
        private final HashMap<K, V> map;
        private int bucket;
        private Entry<K, V> node;

        EntryItr(HashMap<K, V> map) {
            this.map = map;
            advance();
        }

        private void advance() {
            while (node == null && bucket < map.table.length) {
                node = map.table[bucket];
                bucket++;
            }
        }

        public boolean hasNext() {
            return node != null;
        }

        private K lastKey;
        private boolean hasLast;

        public Map.Entry<K, V> next() {
            if (node == null) {
                throw new NoSuchElementException();
            }
            Map.Entry<K, V> entry = node;
            lastKey = node.key;
            hasLast = true;
            node = node.next;
            advance();
            return entry;
        }

        public void remove() {
            if (!hasLast) {
                throw new IllegalStateException();
            }
            hasLast = false;
            map.remove(lastKey);
        }
    }

    private class KeySet implements Set<K> {
        public int size() {
            return HashMap.this.size;
        }

        public boolean isEmpty() {
            return HashMap.this.size == 0;
        }

        public boolean contains(Object o) {
            return HashMap.this.containsKey(o);
        }

        public Iterator<K> iterator() {
            return HashMap.this.keyIterator();
        }

        public Object[] toArray() {
            Object[] out = new Object[HashMap.this.size];
            Iterator<K> it = iterator();
            int i = 0;
            while (it.hasNext()) {
                out[i] = it.next();
                i++;
            }
            return out;
        }

        public boolean add(K e) {
            throw new UnsupportedOperationException();
        }

        public boolean addAll(Collection<? extends K> c) {
            throw new UnsupportedOperationException();
        }

        public boolean remove(Object o) {
            return HashMap.this.remove(o) != null;
        }

        public boolean containsAll(Collection<?> c) {
            Iterator<?> it = c.iterator();
            while (it.hasNext()) {
                if (!HashMap.this.containsKey(it.next())) {
                    return false;
                }
            }
            return true;
        }

        public void clear() {
            HashMap.this.clear();
        }

        public String toString() {
            StringBuilder sb = new StringBuilder();
            sb.append('[');
            Iterator<K> it = iterator();
            boolean first = true;
            while (it.hasNext()) {
                if (!first) {
                    sb.append(", ");
                }
                first = false;
                sb.append(String.valueOf(it.next()));
            }
            sb.append(']');
            return sb.toString();
        }
    }

    private class Values extends AbstractCollection<V> {
        public int size() {
            return HashMap.this.size;
        }

        public boolean isEmpty() {
            return HashMap.this.size == 0;
        }

        public boolean contains(Object o) {
            return HashMap.this.containsValue(o);
        }

        public Iterator<V> iterator() {
            return new Iterator<V>() {
                private final Iterator<Map.Entry<K, V>> it = new EntryItr<K, V>(HashMap.this);

                public boolean hasNext() {
                    return it.hasNext();
                }

                public V next() {
                    return it.next().getValue();
                }

                public void remove() {
                    it.remove();
                }
            };
        }

        public boolean remove(Object o) {
            Iterator<Map.Entry<K, V>> it = new EntryItr<K, V>(HashMap.this);
            while (it.hasNext()) {
                Map.Entry<K, V> e = it.next();
                if (sameValue(o, e.getValue())) {
                    it.remove();
                    return true;
                }
            }
            return false;
        }

        public void clear() {
            HashMap.this.clear();
        }

        public String toString() {
            StringBuilder sb = new StringBuilder();
            sb.append('[');
            Iterator<V> it = iterator();
            boolean first = true;
            while (it.hasNext()) {
                if (!first) {
                    sb.append(", ");
                }
                first = false;
                sb.append(String.valueOf(it.next()));
            }
            sb.append(']');
            return sb.toString();
        }
    }

    private class EntrySet implements Set<Map.Entry<K, V>> {
        public int size() {
            return HashMap.this.size;
        }

        public boolean isEmpty() {
            return HashMap.this.size == 0;
        }

        public boolean contains(Object o) {
            if (!(o instanceof Entry)) {
                return false;
            }
            Map.Entry<?, ?> entry = (Map.Entry<?, ?>) o;
            Object key = entry.getKey();
            if (!HashMap.this.containsKey(key)) {
                return false;
            }
            return sameValue(HashMap.this.get(key), entry.getValue());
        }

        public Iterator<Map.Entry<K, V>> iterator() {
            return new EntryItr<K, V>(HashMap.this);
        }

        public Object[] toArray() {
            Object[] out = new Object[HashMap.this.size];
            Iterator<Map.Entry<K, V>> it = iterator();
            int i = 0;
            while (it.hasNext()) {
                out[i] = it.next();
                i++;
            }
            return out;
        }

        public boolean add(Map.Entry<K, V> e) {
            throw new UnsupportedOperationException();
        }

        public boolean addAll(Collection<? extends Map.Entry<K, V>> c) {
            throw new UnsupportedOperationException();
        }

        public boolean remove(Object o) {
            if (!(o instanceof Entry)) {
                return false;
            }
            Map.Entry<?, ?> entry = (Map.Entry<?, ?>) o;
            Object key = entry.getKey();
            if (!HashMap.this.containsKey(key)) {
                return false;
            }
            HashMap.this.remove(key);
            return true;
        }

        public boolean containsAll(Collection<?> c) {
            Iterator<?> it = c.iterator();
            while (it.hasNext()) {
                if (!contains(it.next())) {
                    return false;
                }
            }
            return true;
        }

        public void clear() {
            HashMap.this.clear();
        }

        public String toString() {
            StringBuilder sb = new StringBuilder();
            sb.append('[');
            Iterator<Map.Entry<K, V>> it = iterator();
            boolean first = true;
            while (it.hasNext()) {
                if (!first) {
                    sb.append(", ");
                }
                first = false;
                Map.Entry<K, V> e = it.next();
                sb.append(String.valueOf(e.getKey()));
                sb.append('=');
                sb.append(String.valueOf(e.getValue()));
            }
            sb.append(']');
            return sb.toString();
        }
    }

    public HashMap(int p0, float p1) {}
}
