package java.util.concurrent.atomic;

public class AtomicInteger {
    private volatile int value;

    public AtomicInteger() {
    }

    public AtomicInteger(int initialValue) {
        value = initialValue;
    }

    public final int get() {
        return value;
    }

    public final void set(int newValue) {
        value = newValue;
    }

    public final void lazySet(int newValue) {
        value = newValue;
    }

    public final boolean compareAndSet(int expect, int update) {
        if (value == expect) {
            value = update;
            return true;
        }
        return false;
    }

    public final boolean weakCompareAndSet(int expect, int update) {
        return compareAndSet(expect, update);
    }

    public final int getAndSet(int newValue) {
        int old = value;
        value = newValue;
        return old;
    }

    public final int getAndIncrement() {
        int old = value;
        value = old + 1;
        return old;
    }

    public final int incrementAndGet() {
        value = value + 1;
        return value;
    }

    public final int getAndDecrement() {
        int old = value;
        value = old - 1;
        return old;
    }

    public final int decrementAndGet() {
        value = value - 1;
        return value;
    }

    public final int addAndGet(int delta) {
        value = value + delta;
        return value;
    }

    public final int getAndAdd(int delta) {
        int old = value;
        value = old + delta;
        return old;
    }

    public String toString() {
        return String.valueOf(value);
    }
}
