package android.util;

public class SparseArray<E> {
    private int[] keys;
    private Object[] values;
    private int size;

    public SparseArray() {
        this(10);
    }

    public SparseArray(int initialCapacity) {
        int cap = initialCapacity < 1 ? 1 : initialCapacity;
        keys = new int[cap];
        values = new Object[cap];
    }

    public E get(int key) {
        return get(key, null);
    }

    @SuppressWarnings("unchecked")
    public E get(int key, E valueIfKeyNotFound) {
        int i = indexOfKey(key);
        if (i < 0) {
            return valueIfKeyNotFound;
        }
        return (E) values[i];
    }

    public void delete(int key) {
        remove(key);
    }

    public void remove(int key) {
        int i = indexOfKey(key);
        if (i >= 0) {
            removeAt(i);
        }
    }

    public void removeAt(int index) {
        for (int i = index; i < size - 1; i++) {
            keys[i] = keys[i + 1];
            values[i] = values[i + 1];
        }
        size--;
        keys[size] = 0;
        values[size] = null;
    }

    public void put(int key, E value) {
        int i = indexOfKey(key);
        if (i >= 0) {
            values[i] = value;
            return;
        }
        int insert = -i - 1;
        if (size == keys.length) {
            int[] nk = new int[size * 2];
            Object[] nv = new Object[size * 2];
            for (int j = 0; j < size; j++) {
                nk[j] = keys[j];
                nv[j] = values[j];
            }
            keys = nk;
            values = nv;
        }
        for (int j = size; j > insert; j--) {
            keys[j] = keys[j - 1];
            values[j] = values[j - 1];
        }
        keys[insert] = key;
        values[insert] = value;
        size++;
    }

    public void append(int key, E value) {
        if (size == keys.length) {
            int[] nk = new int[size * 2];
            Object[] nv = new Object[size * 2];
            for (int j = 0; j < size; j++) {
                nk[j] = keys[j];
                nv[j] = values[j];
            }
            keys = nk;
            values = nv;
        }
        keys[size] = key;
        values[size] = value;
        size++;
    }

    public int size() {
        return size;
    }

    public void clear() {
        for (int i = 0; i < size; i++) {
            keys[i] = 0;
            values[i] = null;
        }
        size = 0;
    }

    public boolean contains(int key) {
        return indexOfKey(key) >= 0;
    }

    public int indexOfKey(int key) {
        int lo = 0;
        int hi = size - 1;
        while (lo <= hi) {
            int mid = (lo + hi) >>> 1;
            int midKey = keys[mid];
            if (midKey < key) {
                lo = mid + 1;
            } else if (midKey > key) {
                hi = mid - 1;
            } else {
                return mid;
            }
        }
        return ~lo;
    }

    public int indexOfValue(E value) {
        for (int i = 0; i < size; i++) {
            if (values[i] == value) {
                return i;
            }
        }
        return -1;
    }

    public int keyAt(int index) {
        return keys[index];
    }

    @SuppressWarnings("unchecked")
    public E valueAt(int index) {
        return (E) values[index];
    }

    public void setValueAt(int index, E value) {
        values[index] = value;
    }

    public String toString() {
        if (size <= 0) {
            return "{}";
        }
        StringBuilder buffer = new StringBuilder();
        buffer.append('{');
        for (int i = 0; i < size; i++) {
            if (i > 0) {
                buffer.append(", ");
            }
            buffer.append(keys[i]);
            buffer.append('=');
            buffer.append(values[i]);
        }
        buffer.append('}');
        return buffer.toString();
    }

    public android.util.SparseArray clone() { return null; }
}
