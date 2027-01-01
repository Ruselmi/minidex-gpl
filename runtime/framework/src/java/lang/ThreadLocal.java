package java.lang;

public class ThreadLocal<T> {
    private T value;

    public ThreadLocal() {
    }

    protected T initialValue() {
        return null;
    }

    public T get() {
        if (value == null) {
            value = initialValue();
        }
        return value;
    }

    public void set(T value) {
        this.value = value;
    }

    public void remove() {
        this.value = null;
    }

    public static <S> ThreadLocal<S> withInitial(java.util.function.Supplier<? extends S> supplier) {
        return new ThreadLocal<S>();
    }
}
