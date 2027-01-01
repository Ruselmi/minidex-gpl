package java.util;

public interface Set<E> extends Collection<E> {
    boolean containsAll(Collection<?> c);

    default java.lang.Object[] toArray(java.lang.Object[] p0) { return null; }

    boolean equals(Object o);

    int hashCode();

    default boolean removeAll(Collection<?> c) {
        boolean changed = false;
        Iterator<E> it = iterator();
        while (it.hasNext()) {
            if (c.contains(it.next())) {
                it.remove();
                changed = true;
            }
        }
        return changed;
    }

    default boolean retainAll(Collection<?> c) {
        boolean changed = false;
        Iterator<E> it = iterator();
        while (it.hasNext()) {
            if (!c.contains(it.next())) {
                it.remove();
                changed = true;
            }
        }
        return changed;
    }
}
