package java.util;

public class ArrayDeque<E> implements Deque<E> {
    private Object[] items;
    private int head;
    private int size;

    public ArrayDeque() {
        items = new Object[16];
    }

    public ArrayDeque(int numElements) {
        int cap = 16;
        while (cap < numElements) {
            cap = cap << 1;
        }
        items = new Object[cap];
    }

    public ArrayDeque(Collection<? extends E> c) {
        this();
        addAll(c);
    }

    private void grow() {
        if (size < items.length) {
            return;
        }
        Object[] next = new Object[items.length * 2];
        for (int i = 0; i < size; i++) {
            next[i] = items[(head + i) % items.length];
        }
        items = next;
        head = 0;
    }

    private int index(int i) {
        return (head + i) % items.length;
    }

    public void addFirst(E e) {
        grow();
        head = (head - 1 + items.length) % items.length;
        items[head] = e;
        size++;
    }

    public void addLast(E e) {
        grow();
        items[index(size)] = e;
        size++;
    }

    public boolean offerFirst(E e) {
        addFirst(e);
        return true;
    }

    public boolean offerLast(E e) {
        addLast(e);
        return true;
    }

    public boolean offer(E e) {
        addLast(e);
        return true;
    }

    public E removeFirst() {
        E v = pollFirst();
        if (v == null) {
            throw new NoSuchElementException();
        }
        return v;
    }

    public E removeLast() {
        E v = pollLast();
        if (v == null) {
            throw new NoSuchElementException();
        }
        return v;
    }

    @SuppressWarnings("unchecked")
    public E pollFirst() {
        if (size == 0) {
            return null;
        }
        E v = (E) items[head];
        items[head] = null;
        head = (head + 1) % items.length;
        size--;
        return v;
    }

    @SuppressWarnings("unchecked")
    public E pollLast() {
        if (size == 0) {
            return null;
        }
        size--;
        int i = index(size);
        E v = (E) items[i];
        items[i] = null;
        return v;
    }

    @SuppressWarnings("unchecked")
    public E getFirst() {
        if (size == 0) {
            throw new NoSuchElementException();
        }
        return (E) items[head];
    }

    @SuppressWarnings("unchecked")
    public E getLast() {
        if (size == 0) {
            throw new NoSuchElementException();
        }
        return (E) items[index(size - 1)];
    }

    @SuppressWarnings("unchecked")
    public E peekFirst() {
        return size == 0 ? null : (E) items[head];
    }

    @SuppressWarnings("unchecked")
    public E peekLast() {
        return size == 0 ? null : (E) items[index(size - 1)];
    }

    @SuppressWarnings("unchecked")
    public E peek() {
        return peekFirst();
    }

    @SuppressWarnings("unchecked")
    public E poll() {
        return pollFirst();
    }

    public E element() {
        return getFirst();
    }

    public E remove() {
        return removeFirst();
    }

    public void push(E e) {
        addFirst(e);
    }

    public E pop() {
        return removeFirst();
    }

    public int size() {
        return size;
    }

    public boolean isEmpty() {
        return size == 0;
    }

    public boolean contains(Object o) {
        for (int i = 0; i < size; i++) {
            Object v = items[index(i)];
            if (o == null ? v == null : o.equals(v)) {
                return true;
            }
        }
        return false;
    }

    public boolean add(E e) {
        addLast(e);
        return true;
    }

    public boolean remove(Object o) {
        for (int i = 0; i < size; i++) {
            Object v = items[index(i)];
            if (o == null ? v == null : o.equals(v)) {
                for (int j = i; j < size - 1; j++) {
                    items[index(j)] = items[index(j + 1)];
                }
                items[index(size - 1)] = null;
                size--;
                return true;
            }
        }
        return false;
    }

    public void clear() {
        for (int i = 0; i < items.length; i++) {
            items[i] = null;
        }
        head = 0;
        size = 0;
    }

    @SuppressWarnings("unchecked")
    public Iterator<E> iterator() {
        return new Iterator<E>() {
            int pos = 0;

            public boolean hasNext() {
                return pos < size;
            }

            public E next() {
                if (pos >= size) {
                    throw new NoSuchElementException();
                }
                E v = (E) items[index(pos)];
                pos++;
                return v;
            }

            public void remove() {
                throw new UnsupportedOperationException();
            }
        };
    }

    public Object[] toArray() {
        Object[] out = new Object[size];
        for (int i = 0; i < size; i++) {
            out[i] = items[index(i)];
        }
        return out;
    }

    public boolean addAll(Collection<? extends E> c) {
        boolean changed = false;
        Iterator<? extends E> it = c.iterator();
        while (it.hasNext()) {
            addLast(it.next());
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

    public java.util.ArrayDeque clone() { return null; }
    public boolean removeLastOccurrence(java.lang.Object p0) { return false; }
}
