package java.util;

public interface SortedSet {
    default java.util.Comparator comparator() { return null; }
    default java.lang.Object first() { return null; }
    default java.util.SortedSet headSet(java.lang.Object p0) { return null; }
    default java.lang.Object last() { return null; }
    default java.util.SortedSet subSet(java.lang.Object p0, java.lang.Object p1) { return null; }
    default java.util.SortedSet tailSet(java.lang.Object p0) { return null; }
}
