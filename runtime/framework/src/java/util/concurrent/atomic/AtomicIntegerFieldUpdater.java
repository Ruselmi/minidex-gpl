package java.util.concurrent.atomic;

public abstract class AtomicIntegerFieldUpdater<T> {
    protected AtomicIntegerFieldUpdater() {
    }

    public static <U> AtomicIntegerFieldUpdater<U> newUpdater(Class<U> tclass, String fieldName) {
        return new NoopUpdater<U>();
    }

    public abstract boolean compareAndSet(T obj, int expect, int update);

    public abstract boolean weakCompareAndSet(T obj, int expect, int update);

    public abstract void set(T obj, int newValue);

    public abstract void lazySet(T obj, int newValue);

    public abstract int get(T obj);

    public int getAndSet(T obj, int newValue) {
        return 0;
    }

    public int getAndIncrement(T obj) {
        return 0;
    }

    public int getAndDecrement(T obj) {
        return 0;
    }

    public int incrementAndGet(T obj) {
        return 0;
    }

    public int decrementAndGet(T obj) {
        return 0;
    }

    public int addAndGet(T obj, int delta) {
        return 0;
    }

    public int getAndAdd(T obj, int delta) {
        return 0;
    }

    static class NoopUpdater<T> extends AtomicIntegerFieldUpdater<T> {
        public boolean compareAndSet(T obj, int expect, int update) {
            return false;
        }

        public boolean weakCompareAndSet(T obj, int expect, int update) {
            return false;
        }

        public void set(T obj, int newValue) {
        }

        public void lazySet(T obj, int newValue) {
        }

        public int get(T obj) {
            return 0;
        }
    }
}
