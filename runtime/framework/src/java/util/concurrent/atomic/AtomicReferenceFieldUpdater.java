package java.util.concurrent.atomic;

public abstract class AtomicReferenceFieldUpdater<T, V> {
    protected AtomicReferenceFieldUpdater() {
    }

    public static <U, W> AtomicReferenceFieldUpdater<U, W> newUpdater(Class<U> tclass, Class<W> vclass, String fieldName) {
        return new NoopUpdater<U, W>();
    }

    public abstract boolean compareAndSet(T obj, V expect, V update);

    public abstract boolean weakCompareAndSet(T obj, V expect, V update);

    public abstract void set(T obj, V newValue);

    public abstract void lazySet(T obj, V newValue);

    public abstract V get(T obj);

    public V getAndSet(T obj, V newValue) {
        set(obj, newValue);
        return null;
    }

    static class NoopUpdater<T, V> extends AtomicReferenceFieldUpdater<T, V> {
        public boolean compareAndSet(T obj, V expect, V update) {
            return false;
        }

        public boolean weakCompareAndSet(T obj, V expect, V update) {
            return false;
        }

        public void set(T obj, V newValue) {
        }

        public void lazySet(T obj, V newValue) {
        }

        public V get(T obj) {
            return null;
        }
    }
}
