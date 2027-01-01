package android.content;

import java.util.HashMap;
import java.util.Map;

public class SharedPreferencesImpl implements SharedPreferences {
    private final HashMap<String, Object> values = new HashMap<String, Object>();
    private OnSharedPreferenceChangeListener[] listeners = new OnSharedPreferenceChangeListener[4];
    private int listenerCount;

    public SharedPreferencesImpl() {}

    public Map<String, Object> getAll() {
        return new HashMap<String, Object>(values);
    }

    public String getString(String key, String defValue) {
        Object v = values.get(key);
        if (v == null) {
            return defValue;
        }
        return (String) v;
    }

    public int getInt(String key, int defValue) {
        Object v = values.get(key);
        if (v == null) {
            return defValue;
        }
        return ((Integer) v).intValue();
    }

    public long getLong(String key, long defValue) {
        Object v = values.get(key);
        if (v == null) {
            return defValue;
        }
        return ((Long) v).longValue();
    }

    public float getFloat(String key, float defValue) {
        Object v = values.get(key);
        if (v == null) {
            return defValue;
        }
        return ((Float) v).floatValue();
    }

    public boolean getBoolean(String key, boolean defValue) {
        Object v = values.get(key);
        if (v == null) {
            return defValue;
        }
        return ((Boolean) v).booleanValue();
    }

    @SuppressWarnings("unchecked")
    public java.util.Set<String> getStringSet(String key, java.util.Set<String> defValues) {
        Object v = values.get(key);
        if (v == null) {
            return defValues;
        }
        return (java.util.Set<String>) v;
    }

    public boolean contains(String key) {
        return values.containsKey(key);
    }

    public Editor edit() {
        return new EditorImpl(this);
    }

    public void registerOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener listener) {
        if (listener == null) {
            return;
        }
        for (int i = 0; i < listenerCount; i++) {
            if (listeners[i] == listener) {
                return;
            }
        }
        if (listenerCount == listeners.length) {
            OnSharedPreferenceChangeListener[] next = new OnSharedPreferenceChangeListener[listenerCount * 2];
            for (int i = 0; i < listenerCount; i++) {
                next[i] = listeners[i];
            }
            listeners = next;
        }
        listeners[listenerCount] = listener;
        listenerCount++;
    }

    public void unregisterOnSharedPreferenceChangeListener(OnSharedPreferenceChangeListener listener) {
        for (int i = 0; i < listenerCount; i++) {
            if (listeners[i] == listener) {
                for (int j = i; j < listenerCount - 1; j++) {
                    listeners[j] = listeners[j + 1];
                }
                listeners[listenerCount - 1] = null;
                listenerCount--;
                return;
            }
        }
    }

    void putValue(String key, Object value) {
        if (value == null) {
            values.remove(key);
        } else {
            values.put(key, value);
        }
    }

    void removeValue(String key) {
        values.remove(key);
    }

    void clearValues() {
        values.clear();
    }

    void notifyChanged(String key) {
        for (int i = 0; i < listenerCount; i++) {
            listeners[i].onSharedPreferenceChanged(this, key);
        }
    }

    private static final class EditorImpl implements Editor {
        private final SharedPreferencesImpl owner;
        private String[] keys = new String[8];
        private Object[] vals = new Object[8];
        private boolean[] removed = new boolean[8];
        private int size;
        private boolean clear;

        EditorImpl(SharedPreferencesImpl owner) {
            this.owner = owner;
        }

        private int indexOf(String key) {
            for (int i = 0; i < size; i++) {
                if (keys[i].equals(key)) {
                    return i;
                }
            }
            return -1;
        }

        private Editor record(String key, Object value, boolean remove) {
            if (key == null) {
                return this;
            }
            int i = indexOf(key);
            if (i < 0) {
                if (size == keys.length) {
                    String[] nk = new String[size * 2];
                    Object[] nv = new Object[size * 2];
                    boolean[] nr = new boolean[size * 2];
                    for (int j = 0; j < size; j++) {
                        nk[j] = keys[j];
                        nv[j] = vals[j];
                        nr[j] = removed[j];
                    }
                    keys = nk;
                    vals = nv;
                    removed = nr;
                }
                keys[size] = key;
                vals[size] = value;
                removed[size] = remove;
                size++;
            } else {
                vals[i] = value;
                removed[i] = remove;
            }
            return this;
        }

        public Editor putString(String key, String value) {
            return value == null ? remove(key) : record(key, value, false);
        }

        public Editor putInt(String key, int value) {
            return record(key, Integer.valueOf(value), false);
        }

        public Editor putLong(String key, long value) {
            return record(key, Long.valueOf(value), false);
        }

        public Editor putFloat(String key, float value) {
            return record(key, Float.valueOf(value), false);
        }

        public Editor putBoolean(String key, boolean value) {
            return record(key, Boolean.valueOf(value), false);
        }

        public Editor putStringSet(String key, java.util.Set<String> values) {
            return values == null ? remove(key) : record(key, values, false);
        }

        public Editor remove(String key) {
            return record(key, null, true);
        }

        public Editor clear() {
            clear = true;
            return this;
        }

        public boolean commit() {
            apply();
            return true;
        }

        public void apply() {
            if (clear) {
                owner.clearValues();
            }
            for (int i = 0; i < size; i++) {
                if (removed[i]) {
                    owner.removeValue(keys[i]);
                } else {
                    owner.putValue(keys[i], vals[i]);
                }
                owner.notifyChanged(keys[i]);
            }
            clear = false;
            for (int i = 0; i < size; i++) {
                keys[i] = null;
                vals[i] = null;
                removed[i] = false;
            }
            size = 0;
        }
    }
}
