package java.util;

public class ArrayList<E> implements List<E> {
    private Object[] data;
    private int size;

    public ArrayList() {
        data = new Object[10];
    }

    public ArrayList(int capacity) {
        if (capacity < 0) {
            throw new IllegalArgumentException();
        }
        data = new Object[capacity];
    }

    public ArrayList(Collection<? extends E> c) {
        data = new Object[10];
        if (c != null) {
            addAll(c);
        }
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    private void ensure(int need) {
        if (need <= data.length) {
            return;
        }
        int cap = data.length == 0 ? 4 : data.length;
        while (cap < need) {
            cap = cap * 2;
        }
        Object[] next = new Object[cap];
        for (int i = 0; i < size; i++) {
            next[i] = data[i];
        }
        data = next;
    }

    public boolean add(E e) {
        ensure(size + 1);
        data[size] = e;
        size++;
        return true;
    }

    public void add(int index, E e) {
        if (index < 0 || index > size) {
            throw new IndexOutOfBoundsException();
        }
        ensure(size + 1);
        for (int i = size; i > index; i--) {
            data[i] = data[i - 1];
        }
        data[index] = e;
        size++;
    }

    @SuppressWarnings("unchecked")
    public E get(int index) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException();
        }
        return (E) data[index];
    }

    @SuppressWarnings("unchecked")
    public E set(int index, E e) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException();
        }
        E old = (E) data[index];
        data[index] = e;
        return old;
    }

    @SuppressWarnings("unchecked")
    public E remove(int index) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException();
        }
        E old = (E) data[index];
        for (int i = index; i < size - 1; i++) {
            data[i] = data[i + 1];
        }
        size--;
        data[size] = null;
        return old;
    }

    public boolean remove(Object o) {
        int i = indexOf(o);
        if (i < 0) {
            return false;
        }
        remove(i);
        return true;
    }

    public void clear() {
        for (int i = 0; i < size; i++) {
            data[i] = null;
        }
        size = 0;
    }

    public boolean contains(Object o) {
        return indexOf(o) >= 0;
    }

    public int indexOf(Object o) {
        if (o == null) {
            for (int i = 0; i < size; i++) {
                if (data[i] == null) {
                    return i;
                }
            }
        } else {
            for (int i = 0; i < size; i++) {
                if (o.equals(data[i])) {
                    return i;
                }
            }
        }
        return -1;
    }

    public Object[] toArray() {
        Object[] out = new Object[size];
        for (int i = 0; i < size; i++) {
            out[i] = data[i];
        }
        return out;
    }

    public boolean addAll(Collection<? extends E> c) {
        boolean changed = false;
        Iterator<? extends E> it = c.iterator();
        while (it.hasNext()) {
            add(it.next());
            changed = true;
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

    public boolean removeAll(Collection<?> c) {
        boolean changed = false;
        for (int i = size - 1; i >= 0; i--) {
            if (c.contains(data[i])) {
                remove(i);
                changed = true;
            }
        }
        return changed;
    }

    public boolean retainAll(Collection<?> c) {
        boolean changed = false;
        for (int i = size - 1; i >= 0; i--) {
            if (!c.contains(data[i])) {
                remove(i);
                changed = true;
            }
        }
        return changed;
    }

    public int lastIndexOf(Object o) {
        for (int i = size - 1; i >= 0; i--) {
            if (o == null ? data[i] == null : o.equals(data[i])) {
                return i;
            }
        }
        return -1;
    }

    public Object[] toArray(Object[] a) {
        Object[] out = a;
        if (out == null || out.length < size) {
            out = new Object[size];
        }
        for (int i = 0; i < size; i++) {
            out[i] = data[i];
        }
        return out;
    }

    public void ensureCapacity(int minCapacity) {
        ensure(minCapacity);
    }

    public Iterator<E> iterator() {
        return new Itr<E>(this);
    }

    public String toString() {
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < size; i++) {
            if (i > 0) {
                sb.append(", ");
            }
            Object e = data[i];
            sb.append(e == this ? "(this Collection)" : String.valueOf(e));
        }
        sb.append(']');
        return sb.toString();
    }

    private static class Itr<E> implements Iterator<E> {
        private final ArrayList<E> list;
        private int index;

        Itr(ArrayList<E> list) {
            this.list = list;
        }

        public boolean hasNext() {
            return index < list.size;
        }

        public E next() {
            if (index >= list.size) {
                throw new NoSuchElementException();
            }
            E value = list.get(index);
            index++;
            return value;
        }

        public void remove() {
            index--;
            list.remove(index);
        }
    }

    public java.lang.Object clone() { return null; }
    public java.util.ListIterator listIterator() { return null; }
    public java.util.ListIterator listIterator(int p0) { return null; }
    public java.util.List subList(int p0, int p1) { return null; }
}
