package android.os;

import java.io.Serializable;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Set;

public class BaseBundle {
    private final HashMap<String, Object> map = new HashMap<String, Object>();

    public BaseBundle() {}

    public BaseBundle(BaseBundle other) {
        if (other != null) {
            putAll(other);
        }
    }

    public void put(String key, Object value) {
        if (value == null) {
            map.remove(key);
            return;
        }
        map.put(key, value);
    }

    public Object get(String key) {
        return map.get(key);
    }

    public boolean containsKey(String key) {
        return map.containsKey(key);
    }

    public boolean isEmpty() {
        return map.isEmpty();
    }

    public int size() {
        return map.size();
    }

    public void remove(String key) {
        map.remove(key);
    }

    public void clear() {
        map.clear();
    }

    public Set<String> keySet() {
        return new HashSet<String>(map.keySet());
    }

    public void putAll(BaseBundle other) {
        if (other == null) {
            return;
        }
        Set<String> keys = other.keySet();
        java.util.Iterator<String> it = keys.iterator();
        while (it.hasNext()) {
            String key = it.next();
            put(key, other.get(key));
        }
    }

    public void putBundle(String key, Bundle value) {
        put(key, value);
    }

    public Bundle getBundle(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (Bundle) v;
    }

    public void putParcelable(String key, Parcelable value) {
        put(key, value);
    }

    @SuppressWarnings("unchecked")
    public <T extends Parcelable> T getParcelable(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (T) v;
    }

    public void putParcelableArray(String key, Parcelable[] value) {
        put(key, value);
    }

    public Parcelable[] getParcelableArray(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (Parcelable[]) v;
    }

    public void putParcelableArrayList(String key, ArrayList<? extends Parcelable> value) {
        put(key, value);
    }

    @SuppressWarnings("unchecked")
    public <T extends Parcelable> ArrayList<T> getParcelableArrayList(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (ArrayList<T>) v;
    }

    public void putSerializable(String key, Serializable value) {
        put(key, value);
    }

    @SuppressWarnings("unchecked")
    public <T extends Serializable> T getSerializable(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (T) v;
    }

    public void putString(String key, String value) {
        put(key, value);
    }

    public String getString(String key) {
        return getString(key, null);
    }

    public String getString(String key, String defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return (String) v;
    }

    public void putCharSequence(String key, CharSequence value) {
        put(key, value);
    }

    public CharSequence getCharSequence(String key) {
        return getCharSequence(key, null);
    }

    public CharSequence getCharSequence(String key, CharSequence defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return (CharSequence) v;
    }

    public void putInt(String key, int value) {
        put(key, Integer.valueOf(value));
    }

    public int getInt(String key) {
        return getInt(key, 0);
    }

    public int getInt(String key, int defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return ((Integer) v).intValue();
    }

    public void putLong(String key, long value) {
        put(key, Long.valueOf(value));
    }

    public long getLong(String key) {
        return getLong(key, 0L);
    }

    public long getLong(String key, long defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return ((Long) v).longValue();
    }

    public void putFloat(String key, float value) {
        put(key, Float.valueOf(value));
    }

    public float getFloat(String key) {
        return getFloat(key, 0f);
    }

    public float getFloat(String key, float defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return ((Float) v).floatValue();
    }

    public void putDouble(String key, double value) {
        put(key, Double.valueOf(value));
    }

    public double getDouble(String key) {
        return getDouble(key, 0.0);
    }

    public double getDouble(String key, double defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return ((Double) v).doubleValue();
    }

    public void putBoolean(String key, boolean value) {
        put(key, Boolean.valueOf(value));
    }

    public boolean getBoolean(String key) {
        return getBoolean(key, false);
    }

    public boolean getBoolean(String key, boolean defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return ((Boolean) v).booleanValue();
    }

    public void putByte(String key, byte value) {
        put(key, Integer.valueOf(value));
    }

    public byte getByte(String key) {
        return getByte(key, (byte) 0);
    }

    public byte getByte(String key, byte defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return (byte) ((Integer) v).intValue();
    }

    public void putShort(String key, short value) {
        put(key, Integer.valueOf(value));
    }

    public short getShort(String key) {
        return getShort(key, (short) 0);
    }

    public short getShort(String key, short defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return (short) ((Integer) v).intValue();
    }

    public void putChar(String key, char value) {
        put(key, Integer.valueOf(value));
    }

    public char getChar(String key) {
        return getChar(key, (char) 0);
    }

    public char getChar(String key, char defaultValue) {
        Object v = get(key);
        if (v == null) {
            return defaultValue;
        }
        return (char) ((Integer) v).intValue();
    }

    public void putStringArray(String key, String[] value) {
        put(key, value);
    }

    public String[] getStringArray(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (String[]) v;
    }

    public void putIntArray(String key, int[] value) {
        put(key, value);
    }

    public int[] getIntArray(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (int[]) v;
    }

    public void putBooleanArray(String key, boolean[] value) {
        put(key, value);
    }

    public boolean[] getBooleanArray(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (boolean[]) v;
    }

    public void putStringArrayList(String key, ArrayList<String> value) {
        put(key, value);
    }

    @SuppressWarnings("unchecked")
    public ArrayList<String> getStringArrayList(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (ArrayList<String>) v;
    }

    public void putIntegerArrayList(String key, ArrayList<Integer> value) {
        put(key, value);
    }

    @SuppressWarnings("unchecked")
    public ArrayList<Integer> getIntegerArrayList(String key) {
        Object v = get(key);
        if (v == null) {
            return null;
        }
        return (ArrayList<Integer>) v;
    }

    public void putDoubleArray(java.lang.String p0, double[] p1) {}
    public void putLongArray(java.lang.String p0, long[] p1) {}
}
