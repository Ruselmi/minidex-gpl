package org.json;

import java.util.Iterator;

public class JSONObject {
    private String[] keys = new String[8];
    private Object[] values = new Object[8];
    private int size;

    public JSONObject() {
    }

    private int indexOf(String name) {
        for (int i = 0; i < size; i++) {
            if (keys[i].equals(name)) {
                return i;
            }
        }
        return -1;
    }

    private void grow() {
        String[] nk = new String[keys.length * 2];
        Object[] nv = new Object[values.length * 2];
        for (int i = 0; i < size; i++) {
            nk[i] = keys[i];
            nv[i] = values[i];
        }
        keys = nk;
        values = nv;
    }

    public JSONObject put(String name, Object value) throws JSONException {
        if (name == null) {
            throw new JSONException("Names must be non-null");
        }
        if (value == null) {
            remove(name);
            return this;
        }
        int i = indexOf(name);
        if (i >= 0) {
            values[i] = value;
            return this;
        }
        if (size == keys.length) {
            grow();
        }
        keys[size] = name;
        values[size] = value;
        size++;
        return this;
    }

    public JSONObject put(String name, boolean value) throws JSONException {
        return put(name, Boolean.valueOf(value));
    }

    public JSONObject put(String name, int value) throws JSONException {
        return put(name, Integer.valueOf(value));
    }

    public JSONObject put(String name, long value) throws JSONException {
        return put(name, Long.valueOf(value));
    }

    public JSONObject put(String name, double value) throws JSONException {
        return put(name, Double.valueOf(value));
    }

    public boolean has(String name) {
        return indexOf(name) >= 0;
    }

    public boolean isNull(String name) {
        int i = indexOf(name);
        return i < 0 || values[i] == null;
    }

    public Object get(String name) throws JSONException {
        int i = indexOf(name);
        if (i < 0) {
            throw new JSONException("No value for " + name);
        }
        return values[i];
    }

    public Object remove(String name) {
        int i = indexOf(name);
        if (i < 0) {
            return null;
        }
        Object old = values[i];
        for (int j = i; j < size - 1; j++) {
            keys[j] = keys[j + 1];
            values[j] = values[j + 1];
        }
        keys[size - 1] = null;
        values[size - 1] = null;
        size--;
        return old;
    }

    public int length() {
        return size;
    }

    public String getString(String name) throws JSONException {
        Object v = get(name);
        if (v instanceof String) {
            return (String) v;
        }
        throw new JSONException("Value for " + name + " is not a String");
    }

    public int getInt(String name) throws JSONException {
        Object v = get(name);
        if (v instanceof Integer) {
            return ((Integer) v).intValue();
        }
        if (v instanceof Long) {
            return (int) ((Long) v).longValue();
        }
        if (v instanceof String) {
            try {
                return Integer.parseInt((String) v);
            } catch (NumberFormatException e) {
                throw new JSONException("Value for " + name + " is not an int");
            }
        }
        throw new JSONException("Value for " + name + " is not an int");
    }

    public boolean getBoolean(String name) throws JSONException {
        Object v = get(name);
        if (v instanceof Boolean) {
            return ((Boolean) v).booleanValue();
        }
        if (v instanceof String) {
            String s = (String) v;
            if (s.equals("true")) {
                return true;
            }
            if (s.equals("false")) {
                return false;
            }
        }
        throw new JSONException("Value for " + name + " is not a boolean");
    }

    public String optString(String name) {
        return optString(name, "");
    }

    public String optString(String name, String fallback) {
        int i = indexOf(name);
        if (i < 0) {
            return fallback;
        }
        Object v = values[i];
        if (v instanceof String) {
            return (String) v;
        }
        return valueToString(v);
    }

    public int optInt(String name) {
        return optInt(name, 0);
    }

    public int optInt(String name, int fallback) {
        try {
            return getInt(name);
        } catch (JSONException e) {
            return fallback;
        }
    }

    public boolean optBoolean(String name) {
        return optBoolean(name, false);
    }

    public boolean optBoolean(String name, boolean fallback) {
        try {
            return getBoolean(name);
        } catch (JSONException e) {
            return fallback;
        }
    }

    public Iterator<String> keys() {
        return new KeysIterator();
    }

    private class KeysIterator implements Iterator<String> {
        private int index;

        public boolean hasNext() {
            return index < size;
        }

        public String next() {
            if (index >= size) {
                throw new java.util.NoSuchElementException();
            }
            String key = keys[index];
            index++;
            return key;
        }

        public void remove() {
            throw new java.lang.UnsupportedOperationException();
        }
    }

    static String quote(String s) {
        StringBuilder sb = new StringBuilder();
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"') {
                sb.append("\\\"");
            } else if (c == '\\') {
                sb.append("\\\\");
            } else if (c == '\n') {
                sb.append("\\n");
            } else if (c == '\r') {
                sb.append("\\r");
            } else if (c == '\t') {
                sb.append("\\t");
            } else {
                sb.append(c);
            }
        }
        sb.append('"');
        return sb.toString();
    }

    static String valueToString(Object v) {
        if (v == null) {
            return "null";
        }
        if (v instanceof String) {
            return quote((String) v);
        }
        if (v instanceof Integer) {
            return String.valueOf(((Integer) v).intValue());
        }
        if (v instanceof Long) {
            return String.valueOf(((Long) v).longValue());
        }
        if (v instanceof Boolean) {
            return ((Boolean) v).booleanValue() ? "true" : "false";
        }
        if (v instanceof JSONObject) {
            return ((JSONObject) v).toString();
        }
        if (v instanceof JSONArray) {
            return ((JSONArray) v).toString();
        }
        return v.toString();
    }

    public String toString() {
        StringBuilder sb = new StringBuilder();
        sb.append('{');
        for (int i = 0; i < size; i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append(quote(keys[i]));
            sb.append(':');
            sb.append(valueToString(values[i]));
        }
        sb.append('}');
        return sb.toString();
    }

    public JSONObject(java.lang.String p0) {}
    public JSONObject(java.util.Map p0) {}
    public double getDouble(java.lang.String p0) { return 0.0; }
    public org.json.JSONArray getJSONArray(java.lang.String p0) { return null; }
    public org.json.JSONObject getJSONObject(java.lang.String p0) { return null; }
    public long getLong(java.lang.String p0) { return 0L; }
    public java.lang.Object opt(java.lang.String p0) { return null; }
    public double optDouble(java.lang.String p0) { return 0.0; }
    public double optDouble(java.lang.String p0, double p1) { return 0.0; }
    public org.json.JSONArray optJSONArray(java.lang.String p0) { return null; }
    public org.json.JSONObject optJSONObject(java.lang.String p0) { return null; }
    public long optLong(java.lang.String p0) { return 0L; }
    public long optLong(java.lang.String p0, long p1) { return 0L; }
    public org.json.JSONObject putOpt(java.lang.String p0, java.lang.Object p1) { return null; }
    public java.lang.String toString(int p0) { return null; }
}
