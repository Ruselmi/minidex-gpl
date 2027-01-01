package java.util;

public class WeakHashMap<K, V> extends HashMap<K, V> {
    public WeakHashMap() {
        super();
    }

    public WeakHashMap(int initialCapacity) {
        super(initialCapacity);
    }

    public WeakHashMap(int initialCapacity, float loadFactor) {
        super(initialCapacity);
    }

    public WeakHashMap(Map<? extends K, ? extends V> m) {
        super(m);
    }
}
