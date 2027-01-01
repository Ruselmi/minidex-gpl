package java.util.concurrent.atomic;

public class AtomicLong {
    private volatile long value;

    public AtomicLong() {
    }

    public AtomicLong(long initialValue) {
        value = initialValue;
    }

    public final long get() {
        return value;
    }

    public final void set(long newValue) {
        value = newValue;
    }

    public final void lazySet(long newValue) {
        value = newValue;
    }

    public final boolean compareAndSet(long expect, long update) {
        if (value == expect) {
            value = update;
            return true;
        }
        return false;
    }

    public final boolean weakCompareAndSet(long expect, long update) {
        return compareAndSet(expect, update);
    }

    public final long getAndSet(long newValue) {
        long old = value;
        value = newValue;
        return old;
    }

    public final long getAndIncrement() {
        long old = value;
        value = old + 1;
        return old;
    }

    public final long incrementAndGet() {
        value = value + 1;
        return value;
    }

    public final long getAndDecrement() {
        long old = value;
        value = old - 1;
        return old;
    }

    public final long decrementAndGet() {
        value = value - 1;
        return value;
    }

    public final long addAndGet(long delta) {
        value = value + delta;
        return value;
    }

    public final long getAndAdd(long delta) {
        long old = value;
        value = old + delta;
        return old;
    }

    public final int intValue() {
        return (int) value;
    }

    public final long longValue() {
        return value;
    }

    public String toString() {
        return String.valueOf(value);
    }
}
