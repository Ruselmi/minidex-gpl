package java.util;

public interface ListIterator {
    default void add(java.lang.Object p0) {}
    default boolean hasNext() { return false; }
    default boolean hasPrevious() { return false; }
    default java.lang.Object next() { return null; }
    default int nextIndex() { return 0; }
    default java.lang.Object previous() { return null; }
    default int previousIndex() { return 0; }
    default void set(java.lang.Object p0) {}
}
