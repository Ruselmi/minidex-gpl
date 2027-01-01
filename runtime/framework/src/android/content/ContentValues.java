package android.content;

import java.util.HashMap;
import java.util.HashSet;
import java.util.Set;

public class ContentValues {
    private final HashMap<String, Object> map = new HashMap<String, Object>();

    public ContentValues() {}

    public ContentValues(int size) {}

    public ContentValues(ContentValues from) {
        if (from != null) {
            map.putAll(from.map);
        }
    }

    public void put(String key, String value) {
        map.put(key, value);
    }

    public void put(String key, Integer value) {
        map.put(key, value);
    }

    public void put(String key, Long value) {
        map.put(key, value);
    }

    public void put(String key, Float value) {
        map.put(key, value);
    }

    public void put(String key, Double value) {
        map.put(key, value);
    }

    public void put(String key, Boolean value) {
        map.put(key, value);
    }

    public void put(String key, byte[] value) {
        map.put(key, value);
    }

    public void putNull(String key) {
        map.put(key, null);
    }

    public void putAll(ContentValues other) {
        if (other != null) {
            map.putAll(other.map);
        }
    }

    public void remove(String key) {
        map.remove(key);
    }

    public void clear() {
        map.clear();
    }

    public int size() {
        return map.size();
    }

    public boolean isEmpty() {
        return map.isEmpty();
    }

    public boolean containsKey(String key) {
        return map.containsKey(key);
    }

    public Set<String> keySet() {
        return new HashSet<String>(map.keySet());
    }

    public Set<java.util.Map.Entry<String, Object>> valueSet() {
        return map.entrySet();
    }

    public Object get(String key) {
        return map.get(key);
    }

    public String getAsString(String key) {
        Object v = map.get(key);
        if (v == null) {
            return null;
        }
        return v.toString();
    }

    public Integer getAsInteger(String key) {
        Object v = map.get(key);
        if (v instanceof Integer) {
            return (Integer) v;
        }
        if (v instanceof Long) {
            return Integer.valueOf((int) ((Long) v).longValue());
        }
        if (v == null) {
            return null;
        }
        return Integer.valueOf(parseInt(v.toString(), 0));
    }

    public Long getAsLong(String key) {
        Object v = map.get(key);
        if (v instanceof Long) {
            return (Long) v;
        }
        if (v instanceof Integer) {
            return Long.valueOf(((Integer) v).intValue());
        }
        if (v == null) {
            return null;
        }
        return Long.valueOf(parseInt(v.toString(), 0));
    }

    public Float getAsFloat(String key) {
        Object v = map.get(key);
        if (v instanceof Float) {
            return (Float) v;
        }
        if (v instanceof Integer) {
            return Float.valueOf((float) ((Integer) v).intValue());
        }
        return null;
    }

    public Double getAsDouble(String key) {
        Object v = map.get(key);
        if (v instanceof Double) {
            return (Double) v;
        }
        if (v instanceof Float) {
            return Double.valueOf((double) ((Float) v).floatValue());
        }
        if (v instanceof Integer) {
            return Double.valueOf((double) ((Integer) v).intValue());
        }
        return null;
    }

    public Boolean getAsBoolean(String key) {
        Object v = map.get(key);
        if (v instanceof Boolean) {
            return (Boolean) v;
        }
        if (v instanceof Integer) {
            return Boolean.valueOf(((Integer) v).intValue() != 0);
        }
        return null;
    }

    public byte[] getAsByteArray(String key) {
        Object v = map.get(key);
        if (v instanceof byte[]) {
            return (byte[]) v;
        }
        return null;
    }

    private static int parseInt(String s, int fallback) {
        if (s == null) {
            return fallback;
        }
        try {
            return Integer.parseInt(s);
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    public String toString() {
        return map.toString();
    }
}
