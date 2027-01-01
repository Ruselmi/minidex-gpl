package java.lang.ref;

public abstract class Reference<T> {
    T referent;
    private ReferenceQueue<? super T> queue;

    Reference(T referent) {
        this.referent = referent;
    }

    Reference(T referent, ReferenceQueue<? super T> queue) {
        this.referent = referent;
        this.queue = queue;
    }

    public T get() {
        return referent;
    }

    public void clear() {
        referent = null;
    }

    public boolean isEnqueued() {
        return false;
    }

    public boolean enqueue() {
        if (queue != null) {
            queue.offer(this);
            return true;
        }
        return false;
    }
}
