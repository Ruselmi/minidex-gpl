package java.util;

public interface Comparator<T> {
    int compare(T o1, T o2);

    static java.util.Comparator comparing(java.util.function.Function p0, java.util.Comparator p1) { return null; }
}
