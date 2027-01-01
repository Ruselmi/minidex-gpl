package org.json;

public class JSONArray {
    private Object[] items = new Object[8];
    private int size;

    public JSONArray() {
    }

    private void grow() {
        Object[] next = new Object[items.length * 2];
        for (int i = 0; i < size; i++) {
            next[i] = items[i];
        }
        items = next;
    }

    public int length() {
        return size;
    }

    public JSONArray put(Object value) {
        if (size == items.length) {
            grow();
        }
        items[size] = value;
        size++;
        return this;
    }

    public JSONArray put(boolean value) {
        return put(Boolean.valueOf(value));
    }

    public JSONArray put(int value) {
        return put(Integer.valueOf(value));
    }

    public JSONArray put(long value) {
        return put(Long.valueOf(value));
    }

    public JSONArray put(double value) {
        return put(Double.valueOf(value));
    }

    public Object get(int index) throws JSONException {
        if (index < 0 || index >= size) {
            throw new JSONException("Index " + index + " out of range");
        }
        return items[index];
    }

    public String getString(int index) throws JSONException {
        Object v = get(index);
        if (v instanceof String) {
            return (String) v;
        }
        throw new JSONException("Value at " + index + " is not a String");
    }

    public int getInt(int index) throws JSONException {
        Object v = get(index);
        if (v instanceof Integer) {
            return ((Integer) v).intValue();
        }
        if (v instanceof Long) {
            return (int) ((Long) v).longValue();
        }
        throw new JSONException("Value at " + index + " is not an int");
    }

    public boolean getBoolean(int index) throws JSONException {
        Object v = get(index);
        if (v instanceof Boolean) {
            return ((Boolean) v).booleanValue();
        }
        throw new JSONException("Value at " + index + " is not a boolean");
    }

    public JSONObject getJSONObject(int index) throws JSONException {
        Object v = get(index);
        if (v instanceof JSONObject) {
            return (JSONObject) v;
        }
        throw new JSONException("Value at " + index + " is not a JSONObject");
    }

    public JSONArray put(int index, Object value) throws JSONException {
        if (index < 0) {
            throw new JSONException("Index " + index + " out of range");
        }
        while (size <= index) {
            put((Object) null);
        }
        items[index] = value;
        return this;
    }

    public JSONObject optJSONObject(int index) {
        if (index < 0 || index >= size) {
            return null;
        }
        Object v = items[index];
        if (v instanceof JSONObject) {
            return (JSONObject) v;
        }
        return null;
    }

    public String toString() {
        StringBuilder sb = new StringBuilder();
        sb.append('[');
        for (int i = 0; i < size; i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append(JSONObject.valueToString(items[i]));
        }
        sb.append(']');
        return sb.toString();
    }

    public JSONArray(java.lang.String p0) {}
    public JSONArray(java.util.Collection p0) {}
    public boolean isNull(int p0) { return false; }
    public java.lang.Object opt(int p0) { return null; }
    public boolean optBoolean(int p0) { return false; }
    public double optDouble(int p0) { return 0.0; }
    public java.lang.String optString(int p0) { return null; }
    public java.lang.String optString(int p0, java.lang.String p1) { return null; }
}
