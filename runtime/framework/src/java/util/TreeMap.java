package java.util;

public class TreeMap<K, V> extends AbstractMap<K, V> {
    private final Comparator<? super K> comparator;
    private final ArrayList<Map.Entry<K, V>> entries = new ArrayList<Map.Entry<K, V>>();

    public TreeMap() {
        this.comparator = null;
    }

    public TreeMap(Comparator<? super K> comparator) {
        this.comparator = comparator;
    }

    public TreeMap(Map<? extends K, ? extends V> m) {
        this.comparator = null;
        putAll(m);
    }

    @SuppressWarnings("unchecked")
    private int compareKeys(Object a, Object b) {
        if (comparator != null) {
            return comparator.compare((K) a, (K) b);
        }
        if (a == null) {
            return b == null ? 0 : -1;
        }
        if (b == null) {
            return 1;
        }
        if (a instanceof String && b instanceof String) {
            return ((String) a).compareTo((String) b);
        }
        if (a instanceof Integer && b instanceof Integer) {
            int x = ((Integer) a).intValue();
            int y = ((Integer) b).intValue();
            return x < y ? -1 : (x == y ? 0 : 1);
        }
        if (a instanceof Boolean && b instanceof Boolean) {
            boolean x = ((Boolean) a).booleanValue();
            boolean y = ((Boolean) b).booleanValue();
            return x == y ? 0 : (x ? 1 : -1);
        }
        if (a instanceof Long && b instanceof Long) {
            long x = ((Long) a).longValue();
            long y = ((Long) b).longValue();
            return x < y ? -1 : (x == y ? 0 : 1);
        }
        String na = String.valueOf(a.getClass().getName());
        String nb = String.valueOf(b.getClass().getName());
        int c = na.compareTo(nb);
        if (c != 0) {
            return c;
        }
        c = a.hashCode() - b.hashCode();
        if (c != 0) {
            return c < 0 ? -1 : 1;
        }
        return a.equals(b) ? 0 : -1;
    }

    private static boolean sameKey(Object a, Object b) {
        if (a == null) {
            return b == null;
        }
        return a.equals(b);
    }

    private int find(Object key) {
        int lo = 0;
        int hi = entries.size() - 1;
        while (lo <= hi) {
            int mid = (lo + hi) >>> 1;
            int c = compareKeys(key, entries.get(mid).getKey());
            if (c < 0) {
                hi = mid - 1;
            } else if (c > 0) {
                lo = mid + 1;
            } else {
                return mid;
            }
        }
        return -(lo + 1);
    }

    public Comparator<? super K> comparator() {
        return comparator;
    }

    public int size() {
        return entries.size();
    }

    public boolean containsKey(Object key) {
        return find(key) >= 0;
    }

    public V get(Object key) {
        int i = find(key);
        return i >= 0 ? entries.get(i).getValue() : null;
    }

    public V put(K key, V value) {
        int i = find(key);
        if (i >= 0) {
            return entries.get(i).setValue(value);
        }
        entries.add(-(i + 1), new AbstractMap.SimpleEntry<K, V>(key, value));
        return null;
    }

    public V remove(Object key) {
        int i = find(key);
        if (i < 0) {
            return null;
        }
        return entries.remove(i).getValue();
    }

    public void clear() {
        entries.clear();
    }

    public K firstKey() {
        return entries.isEmpty() ? null : entries.get(0).getKey();
    }

    public K lastKey() {
        return entries.isEmpty() ? null : entries.get(entries.size() - 1).getKey();
    }

    public Set<Map.Entry<K, V>> entrySet() {
        return new EntrySet();
    }

    public Object clone() {
        TreeMap<K, V> copy = new TreeMap<K, V>(comparator);
        copy.putAll(this);
        return copy;
    }

    private class EntrySet extends AbstractSet<Map.Entry<K, V>> {
        public int size() {
            return entries.size();
        }

        public Iterator<Map.Entry<K, V>> iterator() {
            return new Iterator<Map.Entry<K, V>>() {
                private int index;

                public boolean hasNext() {
                    return index < entries.size();
                }

                public Map.Entry<K, V> next() {
                    if (index >= entries.size()) {
                        throw new NoSuchElementException();
                    }
                    Map.Entry<K, V> e = entries.get(index);
                    index++;
                    return e;
                }

                public void remove() {
                    if (index <= 0 || index > entries.size()) {
                        throw new IllegalStateException();
                    }
                    entries.remove(index - 1);
                    index--;
                }
            };
        }

        public boolean contains(Object o) {
            if (!(o instanceof Map.Entry)) {
                return false;
            }
            Map.Entry<?, ?> e = (Map.Entry<?, ?>) o;
            int i = find(e.getKey());
            if (i < 0) {
                return false;
            }
            Object v = entries.get(i).getValue();
            return v == null ? e.getValue() == null : v.equals(e.getValue());
        }

        public boolean remove(Object o) {
            if (!contains(o)) {
                return false;
            }
            TreeMap.this.remove(((Map.Entry<?, ?>) o).getKey());
            return true;
        }

        public void clear() {
            entries.clear();
        }
    }

    public java.util.Map.Entry ceilingEntry(java.lang.Object p0) { return null; }
    public java.util.NavigableSet descendingKeySet() { return null; }
}
