package java.util.concurrent.atomic;

public abstract class AtomicLongFieldUpdater<T> {
    protected AtomicLongFieldUpdater() {
    }

    public static <U> AtomicLongFieldUpdater<U> newUpdater(Class<U> tclass, String fieldName) {
        return new NoopUpdater<U>();
    }

    public abstract boolean compareAndSet(T obj, long expect, long update);

    public abstract boolean weakCompareAndSet(T obj, long expect, long update);

    public abstract void set(T obj, long newValue);

    public abstract void lazySet(T obj, long newValue);

    public abstract long get(T obj);

    public long getAndSet(T obj, long newValue) {
        return 0L;
    }

    public long getAndIncrement(T obj) {
        return 0L;
    }

    public long getAndDecrement(T obj) {
        return 0L;
    }

    public long incrementAndGet(T obj) {
        return 0L;
    }

    public long decrementAndGet(T obj) {
        return 0L;
    }

    public long addAndGet(T obj, long delta) {
        return 0L;
    }

    public long getAndAdd(T obj, long delta) {
        return 0L;
    }

    static class NoopUpdater<T> extends AtomicLongFieldUpdater<T> {
        public boolean compareAndSet(T obj, long expect, long update) {
            return false;
        }

        public boolean weakCompareAndSet(T obj, long expect, long update) {
            return false;
        }

        public void set(T obj, long newValue) {
        }

        public void lazySet(T obj, long newValue) {
        }

        public long get(T obj) {
            return 0L;
        }
    }
}
