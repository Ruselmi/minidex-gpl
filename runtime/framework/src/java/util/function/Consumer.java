package java.util.function;

public interface Consumer<T> {
    void accept(T t);

    default Consumer<T> andThen(Consumer<? super T> after) {
        return new Consumer<T>() {
            public void accept(T t) {
                Consumer.this.accept(t);
                after.accept(t);
            }
        };
    }
}
