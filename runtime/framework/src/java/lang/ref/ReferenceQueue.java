package java.lang.ref;

import java.util.LinkedList;

public class ReferenceQueue<T> {
    private final LinkedList<Reference<? extends T>> queue = new LinkedList<Reference<? extends T>>();

    public ReferenceQueue() {
    }

    synchronized void offer(Reference<? extends T> ref) {
        queue.addLast(ref);
    }

    public synchronized Reference<? extends T> poll() {
        return queue.isEmpty() ? null : queue.removeFirst();
    }

    public synchronized Reference<? extends T> remove() throws InterruptedException {
        while (queue.isEmpty()) {
            wait();
        }
        return queue.removeFirst();
    }

    public synchronized Reference<? extends T> remove(long timeout) throws InterruptedException {
        return poll();
    }
}
