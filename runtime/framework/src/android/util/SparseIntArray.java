package android.util;

public class SparseIntArray {
    private int[] keys;
    private int[] values;
    private int size;

    public SparseIntArray() {
        this(10);
    }

    public SparseIntArray(int initialCapacity) {
        int cap = initialCapacity < 1 ? 1 : initialCapacity;
        keys = new int[cap];
        values = new int[cap];
    }

    public int get(int key) {
        return get(key, 0);
    }

    public int get(int key, int valueIfKeyNotFound) {
        int i = indexOfKey(key);
        if (i < 0) {
            return valueIfKeyNotFound;
        }
        return values[i];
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
        values[size] = 0;
    }

    public void put(int key, int value) {
        int i = indexOfKey(key);
        if (i >= 0) {
            values[i] = value;
            return;
        }
        int insert = -i - 1;
        if (size == keys.length) {
            int[] nk = new int[size * 2];
            int[] nv = new int[size * 2];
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

    public void append(int key, int value) {
        if (size == keys.length) {
            int[] nk = new int[size * 2];
            int[] nv = new int[size * 2];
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
            values[i] = 0;
        }
        size = 0;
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

    public int indexOfValue(int value) {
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

    public int valueAt(int index) {
        return values[index];
    }

    public void setValueAt(int index, int value) {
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
}
