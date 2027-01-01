package java.util;

public class Collections {
    private static final List<Object> EMPTY_LIST = new EmptyList();
    private static final Set<Object> EMPTY_SET = new EmptySet();
    private static final Map<Object, Object> EMPTY_MAP = new HashMap<Object, Object>();

    private Collections() {
    }

    @SuppressWarnings("unchecked")
    public static final <T> List<T> emptyList() {
        return (List<T>) EMPTY_LIST;
    }

    @SuppressWarnings("unchecked")
    public static final <T> Set<T> emptySet() {
        return (Set<T>) EMPTY_SET;
    }

    @SuppressWarnings("unchecked")
    public static final <K, V> Map<K, V> emptyMap() {
        return (Map<K, V>) EMPTY_MAP;
    }

    public static <T> Set<T> singleton(T o) {
        HashSet<T> set = new HashSet<T>();
        set.add(o);
        return set;
    }

    public static <T> List<T> singletonList(T o) {
        ArrayList<T> list = new ArrayList<T>(1);
        list.add(o);
        return list;
    }

    public static <K, V> Map<K, V> singletonMap(K key, V value) {
        HashMap<K, V> map = new HashMap<K, V>(1);
        map.put(key, value);
        return map;
    }

    public static <T> List<T> unmodifiableList(List<? extends T> list) {
        return (List<T>) list;
    }

    public static <T> Set<T> unmodifiableSet(Set<? extends T> s) {
        return (Set<T>) s;
    }

    public static <K, V> Map<K, V> unmodifiableMap(Map<? extends K, ? extends V> m) {
        return (Map<K, V>) m;
    }

    public static <T> Collection<T> unmodifiableCollection(Collection<? extends T> c) {
        return (Collection<T>) c;
    }

    public static <T> List<T> synchronizedList(List<T> list) {
        return list;
    }

    public static <T> Set<T> synchronizedSet(Set<T> s) {
        return s;
    }

    public static <K, V> Map<K, V> synchronizedMap(Map<K, V> m) {
        return m;
    }

    public static <T> Collection<T> synchronizedCollection(Collection<T> c) {
        return c;
    }

    public static <T> List<T> checkedList(List<T> list, Class<T> type) {
        return list;
    }

    public static <K, V> Map<K, V> checkedMap(Map<K, V> m, Class<K> keyType, Class<V> valueType) {
        return m;
    }

    public static <T> boolean addAll(Collection<? super T> c, T... elements) {
        boolean changed = false;
        for (int i = 0; i < elements.length; i++) {
            if (c.add(elements[i])) {
                changed = true;
            }
        }
        return changed;
    }

    public static void reverse(List<?> list) {
        int size = list.size();
        for (int i = 0; i < size / 2; i++) {
            Object tmp = list.get(i);
            setAt(list, i, list.get(size - 1 - i));
            setAt(list, size - 1 - i, tmp);
        }
    }

    @SuppressWarnings("unchecked")
    private static <T> void setAt(List<?> list, int index, Object value) {
        ((List<T>) list).set(index, (T) value);
    }

    public static void swap(List<?> list, int i, int j) {
        Object tmp = list.get(i);
        setAt(list, i, list.get(j));
        setAt(list, j, tmp);
    }

    @SuppressWarnings("unchecked")
    public static <T extends Comparable<? super T>> void sort(List<T> list) {
        Object[] arr = list.toArray();
        for (int i = 1; i < arr.length; i++) {
            T v = (T) arr[i];
            int j = i - 1;
            while (j >= 0 && ((Comparable<T>) arr[j]).compareTo(v) > 0) {
                arr[j + 1] = arr[j];
                j--;
            }
            arr[j + 1] = v;
        }
        for (int i = 0; i < arr.length; i++) {
            setAt(list, i, arr[i]);
        }
    }

    public static <T> void sort(List<T> list, Comparator<? super T> c) {
        Object[] arr = list.toArray();
        for (int i = 1; i < arr.length; i++) {
            T v = (T) arr[i];
            int j = i - 1;
            while (j >= 0 && c.compare(castT(arr[j]), v) > 0) {
                arr[j + 1] = arr[j];
                j--;
            }
            arr[j + 1] = v;
        }
        for (int i = 0; i < arr.length; i++) {
            setAt(list, i, arr[i]);
        }
    }

    @SuppressWarnings("unchecked")
    private static <T> T castT(Object o) {
        return (T) o;
    }

    public static <T> int binarySearch(List<? extends Comparable<? super T>> list, T key) {
        int lo = 0;
        int hi = list.size() - 1;
        while (lo <= hi) {
            int mid = (lo + hi) >>> 1;
            int cmp = list.get(mid).compareTo(key);
            if (cmp < 0) {
                lo = mid + 1;
            } else if (cmp > 0) {
                hi = mid - 1;
            } else {
                return mid;
            }
        }
        return -(lo + 1);
    }

    public static <T> int binarySearch(List<? extends T> list, T key, Comparator<? super T> c) {
        int lo = 0;
        int hi = list.size() - 1;
        while (lo <= hi) {
            int mid = (lo + hi) >>> 1;
            int cmp = c.compare(list.get(mid), key);
            if (cmp < 0) {
                lo = mid + 1;
            } else if (cmp > 0) {
                hi = mid - 1;
            } else {
                return mid;
            }
        }
        return -(lo + 1);
    }

    @SuppressWarnings("unchecked")
    public static <T extends Object & Comparable<? super T>> T max(Collection<? extends T> coll) {
        T best = null;
        for (T e : coll) {
            if (best == null || ((Comparable<T>) e).compareTo(best) > 0) {
                best = e;
            }
        }
        return best;
    }

    @SuppressWarnings("unchecked")
    public static <T extends Object & Comparable<? super T>> T min(Collection<? extends T> coll) {
        T best = null;
        for (T e : coll) {
            if (best == null || ((Comparable<T>) e).compareTo(best) < 0) {
                best = e;
            }
        }
        return best;
    }

    public static <T> T max(Collection<? extends T> coll, Comparator<? super T> comp) {
        T best = null;
        boolean first = true;
        for (T e : coll) {
            if (first || comp.compare(e, best) > 0) {
                best = e;
                first = false;
            }
        }
        return best;
    }

    public static <T> T min(Collection<? extends T> coll, Comparator<? super T> comp) {
        T best = null;
        boolean first = true;
        for (T e : coll) {
            if (first || comp.compare(e, best) < 0) {
                best = e;
                first = false;
            }
        }
        return best;
    }

    public static int frequency(Collection<?> c, Object o) {
        int n = 0;
        for (Object e : c) {
            if (o == null ? e == null : o.equals(e)) {
                n++;
            }
        }
        return n;
    }

    public static <T> boolean replaceAll(List<T> list, T oldVal, T newVal) {
        boolean changed = false;
        for (int i = 0; i < list.size(); i++) {
            T e = list.get(i);
            if (oldVal == null ? e == null : oldVal.equals(e)) {
                list.set(i, newVal);
                changed = true;
            }
        }
        return changed;
    }

    public static <T> void fill(List<? super T> list, T obj) {
        for (int i = 0; i < list.size(); i++) {
            list.set(i, obj);
        }
    }

    public static <T> void copy(List<? super T> dest, List<? extends T> src) {
        for (int i = 0; i < src.size(); i++) {
            dest.set(i, src.get(i));
        }
    }

    public static <T> List<T> nCopies(int n, T o) {
        ArrayList<T> list = new ArrayList<T>(n);
        for (int i = 0; i < n; i++) {
            list.add(o);
        }
        return list;
    }

    public static void rotate(List<?> list, int distance) {
        int size = list.size();
        if (size == 0) {
            return;
        }
        int d = ((distance % size) + size) % size;
        for (int i = 0; i < d; i++) {
            Object last = list.get(size - 1);
            for (int j = size - 1; j > 0; j--) {
                setAt(list, j, list.get(j - 1));
            }
            setAt(list, 0, last);
        }
    }

    public static void shuffle(List<?> list) {
    }

    public static <E> Enumeration<E> enumeration(Collection<E> c) {
        final Iterator<E> it = c.iterator();
        return new Enumeration<E>() {
            public boolean hasMoreElements() {
                return it.hasNext();
            }

            public E nextElement() {
                return it.next();
            }
        };
    }

    public static <T> Set<T> newSetFromMap(Map<T, Boolean> map) {
        HashSet<T> set = new HashSet<T>();
        for (Map.Entry<T, Boolean> e : map.entrySet()) {
            set.add(e.getKey());
        }
        return set;
    }

    public static <T> Queue<T> asLifoQueue(Deque<T> deque) {
        return new ArrayDeque<T>(deque);
    }

    public static <T> Comparator<T> reverseOrder() {
        return new Comparator<T>() {
            @SuppressWarnings("unchecked")
            public int compare(T a, T b) {
                return ((Comparable<T>) b).compareTo(a);
            }
        };
    }

    private static class EmptyList extends ArrayList<Object> {
        public boolean add(Object e) {
            throw new UnsupportedOperationException();
        }

        public void add(int index, Object e) {
            throw new UnsupportedOperationException();
        }

        public Object set(int index, Object e) {
            throw new UnsupportedOperationException();
        }

        public Object remove(int index) {
            throw new UnsupportedOperationException();
        }

        public boolean remove(Object o) {
            throw new UnsupportedOperationException();
        }

        public void clear() {
            throw new UnsupportedOperationException();
        }
    }

    private static class EmptySet extends HashSet<Object> {
        public boolean add(Object e) {
            throw new UnsupportedOperationException();
        }

        public boolean remove(Object o) {
            throw new UnsupportedOperationException();
        }

        public void clear() {
            throw new UnsupportedOperationException();
        }
    }

    public static java.util.ArrayList list(java.util.Enumeration p0) { return null; }
}
