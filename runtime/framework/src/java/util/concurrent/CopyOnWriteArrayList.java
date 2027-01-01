package java.util.concurrent;

import java.util.ArrayList;
import java.util.Collection;
import java.util.Iterator;
import java.util.List;

public class CopyOnWriteArrayList<E> implements List<E>, Cloneable {
    private final ArrayList<E> delegate = new ArrayList<E>();

    public CopyOnWriteArrayList() {
    }

    public CopyOnWriteArrayList(Collection<? extends E> c) {
        if (c != null) {
            addAll(c);
        }
    }

    public CopyOnWriteArrayList(E[] toCopyIn) {
        if (toCopyIn != null) {
            for (int i = 0; i < toCopyIn.length; i++) {
                add(toCopyIn[i]);
            }
        }
    }

    public synchronized int size() {
        return delegate.size();
    }

    public synchronized boolean isEmpty() {
        return delegate.isEmpty();
    }

    public synchronized boolean contains(Object o) {
        return delegate.contains(o);
    }

    public synchronized Object[] toArray() {
        return delegate.toArray();
    }

    public synchronized boolean add(E e) {
        return delegate.add(e);
    }

    public synchronized boolean addAll(Collection<? extends E> c) {
        return delegate.addAll(c);
    }

    public synchronized boolean addAll(int index, Collection<? extends E> c) {
        boolean changed = false;
        Iterator<? extends E> it = c.iterator();
        int i = index;
        while (it.hasNext()) {
            delegate.add(i, it.next());
            i++;
            changed = true;
        }
        return changed;
    }

    public synchronized void add(int index, E e) {
        delegate.add(index, e);
    }

    public synchronized boolean addIfAbsent(E e) {
        if (delegate.contains(e)) {
            return false;
        }
        delegate.add(e);
        return true;
    }

    public synchronized int addAllAbsent(Collection<? extends E> c) {
        int added = 0;
        Iterator<? extends E> it = c.iterator();
        while (it.hasNext()) {
            E e = it.next();
            if (!delegate.contains(e)) {
                delegate.add(e);
                added++;
            }
        }
        return added;
    }

    public synchronized void clear() {
        delegate.clear();
    }

    public synchronized boolean remove(Object o) {
        return delegate.remove(o);
    }

    public synchronized E remove(int index) {
        return delegate.remove(index);
    }

    public synchronized boolean removeAll(Collection<?> c) {
        return delegate.removeAll(c);
    }

    public synchronized boolean retainAll(Collection<?> c) {
        return delegate.retainAll(c);
    }

    public synchronized boolean containsAll(Collection<?> c) {
        return delegate.containsAll(c);
    }

    public synchronized E get(int index) {
        return delegate.get(index);
    }

    public synchronized E set(int index, E e) {
        return delegate.set(index, e);
    }

    public synchronized int indexOf(Object o) {
        return delegate.indexOf(o);
    }

    public synchronized int lastIndexOf(Object o) {
        return delegate.lastIndexOf(o);
    }

    public synchronized Iterator<E> iterator() {
        return delegate.iterator();
    }
}
