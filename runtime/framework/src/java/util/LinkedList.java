package java.util;

public class LinkedList<E> implements List<E>, Deque<E> {
    private static class Node {
        Object item;
        Node prev;
        Node next;

        Node(Object item) {
            this.item = item;
        }
    }

    private Node first;
    private Node last;
    private int size;

    public LinkedList() {
    }

    public LinkedList(Collection<? extends E> c) {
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

    private Node nodeAt(int index) {
        if (index < 0 || index >= size) {
            throw new IndexOutOfBoundsException();
        }
        Node n;
        if (index < size / 2) {
            n = first;
            for (int i = 0; i < index; i++) {
                n = n.next;
            }
        } else {
            n = last;
            for (int i = size - 1; i > index; i--) {
                n = n.prev;
            }
        }
        return n;
    }

    public boolean add(E e) {
        Node n = new Node(e);
        if (last == null) {
            first = n;
            last = n;
        } else {
            n.prev = last;
            last.next = n;
            last = n;
        }
        size++;
        return true;
    }

    public void add(int index, E e) {
        if (index < 0 || index > size) {
            throw new IndexOutOfBoundsException();
        }
        if (index == size) {
            add(e);
            return;
        }
        Node target = nodeAt(index);
        Node n = new Node(e);
        n.prev = target.prev;
        n.next = target;
        if (target.prev == null) {
            first = n;
        } else {
            target.prev.next = n;
        }
        target.prev = n;
        size++;
    }

    @SuppressWarnings("unchecked")
    public E get(int index) {
        return (E) nodeAt(index).item;
    }

    @SuppressWarnings("unchecked")
    public E set(int index, E e) {
        Node n = nodeAt(index);
        E old = (E) n.item;
        n.item = e;
        return old;
    }

    @SuppressWarnings("unchecked")
    public E remove(int index) {
        Node n = nodeAt(index);
        E old = (E) n.item;
        unlink(n);
        return old;
    }

    public boolean remove(Object o) {
        for (Node n = first; n != null; n = n.next) {
            boolean match = o == null ? n.item == null : o.equals(n.item);
            if (match) {
                unlink(n);
                return true;
            }
        }
        return false;
    }

    private void unlink(Node n) {
        if (n.prev == null) {
            first = n.next;
        } else {
            n.prev.next = n.next;
        }
        if (n.next == null) {
            last = n.prev;
        } else {
            n.next.prev = n.prev;
        }
        n.prev = null;
        n.next = null;
        size--;
    }

    public void clear() {
        first = null;
        last = null;
        size = 0;
    }

    public boolean contains(Object o) {
        return indexOf(o) >= 0;
    }

    public int indexOf(Object o) {
        int i = 0;
        for (Node n = first; n != null; n = n.next) {
            boolean match = o == null ? n.item == null : o.equals(n.item);
            if (match) {
                return i;
            }
            i++;
        }
        return -1;
    }

    public Object[] toArray() {
        Object[] out = new Object[size];
        int i = 0;
        for (Node n = first; n != null; n = n.next) {
            out[i] = n.item;
            i++;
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

    public Iterator<E> iterator() {
        return new Itr<E>(this);
    }

    public String toString() {
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        Node n = first;
        boolean firstItem = true;
        while (n != null) {
            if (!firstItem) {
                sb.append(", ");
            }
            firstItem = false;
            sb.append(n.item == this ? "(this Collection)" : String.valueOf(n.item));
            n = n.next;
        }
        sb.append(']');
        return sb.toString();
    }

    public void addFirst(E e) {
        add(0, e);
    }

    public void addLast(E e) {
        add(e);
    }

    @SuppressWarnings("unchecked")
    public E getFirst() {
        if (first == null) {
            throw new NoSuchElementException();
        }
        return (E) first.item;
    }

    @SuppressWarnings("unchecked")
    public E getLast() {
        if (last == null) {
            throw new NoSuchElementException();
        }
        return (E) last.item;
    }

    public E removeFirst() {
        if (first == null) {
            throw new NoSuchElementException();
        }
        E v = get(0);
        unlink(first);
        return v;
    }

    public E removeLast() {
        if (last == null) {
            throw new NoSuchElementException();
        }
        E v = get(size - 1);
        unlink(last);
        return v;
    }

    public boolean offer(E e) {
        return add(e);
    }

    public boolean offerFirst(E e) {
        addFirst(e);
        return true;
    }

    public boolean offerLast(E e) {
        addLast(e);
        return true;
    }

    public E poll() {
        return first == null ? null : removeFirst();
    }

    public E pollFirst() {
        return first == null ? null : removeFirst();
    }

    public E pollLast() {
        return last == null ? null : removeLast();
    }

    public E peek() {
        return first == null ? null : getFirst();
    }

    public E peekFirst() {
        return peek();
    }

    public E peekLast() {
        return last == null ? null : getLast();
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

    private static class Itr<E> implements Iterator<E> {
        private final LinkedList<E> list;
        private Node nextNode;

        Itr(LinkedList<E> list) {
            this.list = list;
            this.nextNode = list.first;
        }

        public boolean hasNext() {
            return nextNode != null;
        }

        @SuppressWarnings("unchecked")
        private Node lastNode;

        public E next() {
            if (nextNode == null) {
                throw new NoSuchElementException();
            }
            lastNode = nextNode;
            E value = (E) nextNode.item;
            nextNode = nextNode.next;
            return value;
        }

        public void remove() {
            if (lastNode == null) {
                throw new IllegalStateException();
            }
            list.unlink(lastNode);
            lastNode = null;
        }
    }
}
