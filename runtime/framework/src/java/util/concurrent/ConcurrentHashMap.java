package java.util.concurrent;

import java.util.Enumeration;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;

public class ConcurrentHashMap<K, V> extends HashMap<K, V> implements ConcurrentMap<K, V> {
    public ConcurrentHashMap() {
        super();
    }

    public ConcurrentHashMap(int initialCapacity) {
        super(initialCapacity);
    }

    public ConcurrentHashMap(int initialCapacity, float loadFactor) {
        super(initialCapacity);
    }

    public ConcurrentHashMap(Map<? extends K, ? extends V> m) {
        super(m);
    }

    public V putIfAbsent(K key, V value) {
        if (containsKey(key)) {
            return get(key);
        }
        put(key, value);
        return null;
    }

    public boolean remove(Object key, Object value) {
        if (!containsKey(key)) {
            return false;
        }
        Object current = get(key);
        if (current == null ? value == null : current.equals(value)) {
            remove(key);
            return true;
        }
        return false;
    }

    public boolean replace(K key, V oldValue, V newValue) {
        if (!containsKey(key)) {
            return false;
        }
        Object current = get(key);
        if (current == null ? oldValue == null : current.equals(oldValue)) {
            put(key, newValue);
            return true;
        }
        return false;
    }

    public V replace(K key, V value) {
        if (!containsKey(key)) {
            return null;
        }
        return put(key, value);
    }

    public Enumeration<K> keys() {
        return new Enumeration<K>() {
            private final Iterator<K> it = keySet().iterator();

            public boolean hasMoreElements() {
                return it.hasNext();
            }

            public K nextElement() {
                return it.next();
            }
        };
    }

    public Enumeration<V> elements() {
        return new Enumeration<V>() {
            private final Iterator<Map.Entry<K, V>> it = entrySet().iterator();

            public boolean hasMoreElements() {
                return it.hasNext();
            }

            public V nextElement() {
                return it.next().getValue();
            }
        };
    }

    public ConcurrentHashMap(int p0, float p1, int p2) {}
}
