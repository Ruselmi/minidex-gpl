package java.util.concurrent;

public interface BlockingQueue {
    default boolean add(java.lang.Object p0) { return false; }
    default boolean offer(java.lang.Object p0) { return false; }
    default void put(java.lang.Object p0) {}
    default java.lang.Object take() { return null; }
}
