package java.util;

public interface SortedMap {
    default java.util.Comparator comparator() { return null; }
    default java.lang.Object firstKey() { return null; }
    default java.util.SortedMap headMap(java.lang.Object p0) { return null; }
    default java.lang.Object lastKey() { return null; }
    default java.util.SortedMap subMap(java.lang.Object p0, java.lang.Object p1) { return null; }
    default java.util.SortedMap tailMap(java.lang.Object p0) { return null; }
}
