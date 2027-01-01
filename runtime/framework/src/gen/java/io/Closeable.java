package java.io;

public interface Closeable {
    default void close() {}
}
