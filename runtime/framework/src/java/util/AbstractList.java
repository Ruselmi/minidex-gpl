package java.util;

public abstract class AbstractList<E> extends AbstractCollection<E> implements List<E> {
    protected int modCount;

    protected AbstractList() {
    }

    public abstract E get(int index);

    public int size() {
        return 0;
    }

    public boolean add(E e) {
        add(size(), e);
        return true;
    }

    public void add(int index, E element) {
        throw new UnsupportedOperationException();
    }

    public E set(int index, E element) {
        throw new UnsupportedOperationException();
    }

    public E remove(int index) {
        throw new UnsupportedOperationException();
    }

    public Iterator<E> iterator() {
        return new Itr<E>(this);
    }

    public int indexOf(Object o) {
        for (int i = 0; i < size(); i++) {
            E e = get(i);
            if (o == null ? e == null : o.equals(e)) {
                return i;
            }
        }
        return -1;
    }

    public int lastIndexOf(Object o) {
        for (int i = size() - 1; i >= 0; i--) {
            E e = get(i);
            if (o == null ? e == null : o.equals(e)) {
                return i;
            }
        }
        return -1;
    }

    public void clear() {
        int n = size();
        for (int i = 0; i < n; i++) {
            remove(0);
        }
    }

    public boolean equals(Object o) {
        if (o == this) {
            return true;
        }
        if (!(o instanceof List)) {
            return false;
        }
        List<?> other = (List<?>) o;
        if (other.size() != size()) {
            return false;
        }
        for (int i = 0; i < size(); i++) {
            E a = get(i);
            Object b = other.get(i);
            if (a == null ? b != null : !a.equals(b)) {
                return false;
            }
        }
        return true;
    }

    public int hashCode() {
        int h = 1;
        for (int i = 0; i < size(); i++) {
            E e = get(i);
            h = 31 * h + (e == null ? 0 : e.hashCode());
        }
        return h;
    }

    static class Itr<E> implements Iterator<E> {
        final AbstractList<E> list;
        int cursor;

        Itr(AbstractList<E> list) {
            this.list = list;
        }

        public boolean hasNext() {
            return cursor < list.size();
        }

        public E next() {
            if (cursor >= list.size()) {
                throw new NoSuchElementException();
            }
            E v = list.get(cursor);
            cursor++;
            return v;
        }

        public void remove() {
            cursor--;
            list.remove(cursor);
        }
    }

    public boolean addAll(int p0, java.util.Collection p1) { return false; }
}
