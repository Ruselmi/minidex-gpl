package java.util.concurrent.locks;

public interface Lock {
    default void lock() {}
    default void unlock() {}
}
