package java.util;

public class LinkedHashSet<E> extends AbstractSet<E> implements Set<E> {
    private static final Object PRESENT = new Object();

    private final LinkedHashMap<E, Object> map;

    public LinkedHashSet() {
        map = new LinkedHashMap<E, Object>();
    }

    public LinkedHashSet(int initialCapacity) {
        map = new LinkedHashMap<E, Object>(initialCapacity);
    }

    public LinkedHashSet(int initialCapacity, float loadFactor) {
        map = new LinkedHashMap<E, Object>(initialCapacity, loadFactor);
    }

    public LinkedHashSet(Collection<? extends E> c) {
        this();
        addAll(c);
    }

    public int size() {
        return map.size();
    }

    public boolean isEmpty() {
        return map.isEmpty();
    }

    public boolean contains(Object o) {
        return map.containsKey(o);
    }

    public boolean add(E e) {
        return map.put(e, PRESENT) == null;
    }

    public boolean remove(Object o) {
        return map.remove(o) != null;
    }

    public boolean addAll(Collection<? extends E> c) {
        boolean changed = false;
        Iterator<? extends E> it = c.iterator();
        while (it.hasNext()) {
            if (add(it.next())) {
                changed = true;
            }
        }
        return changed;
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
        map.clear();
    }

    public Iterator<E> iterator() {
        return map.keySet().iterator();
    }

    public Object[] toArray() {
        Object[] out = new Object[map.size()];
        Iterator<E> it = iterator();
        int i = 0;
        while (it.hasNext()) {
            out[i] = it.next();
            i++;
        }
        return out;
    }

    public String toString() {
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        Iterator<E> it = iterator();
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

    public Object clone() {
        LinkedHashSet<E> copy = new LinkedHashSet<E>();
        copy.addAll(this);
        return copy;
    }
}
