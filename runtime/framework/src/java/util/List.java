package java.util;

public interface List<E> extends Collection<E> {
    int size();

    boolean isEmpty();

    boolean contains(Object o);

    Object[] toArray();

    boolean add(E e);

    void add(int index, E e);

    E get(int index);

    E set(int index, E e);

    E remove(int index);

    boolean remove(Object o);

    int indexOf(Object o);

    void clear();

    Iterator<E> iterator();

    default int lastIndexOf(java.lang.Object p0) { return 0; }
    default java.util.ListIterator listIterator() { return null; }
    default java.util.ListIterator listIterator(int p0) { return null; }
    default java.util.List subList(int p0, int p1) { return null; }
    default java.lang.Object[] toArray(java.lang.Object[] p0) { return null; }

    boolean equals(Object o);

    int hashCode();

    default boolean addAll(int index, Collection<? extends E> c) {
        boolean changed = false;
        for (Object e : c) {
            add(index, (E) e);
            index++;
            changed = true;
        }
        return changed;
    }

    default boolean containsAll(Collection<?> c) {
        for (Object o : c) {
            if (!contains(o)) {
                return false;
            }
        }
        return true;
    }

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
