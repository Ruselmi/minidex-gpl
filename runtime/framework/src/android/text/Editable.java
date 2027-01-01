package android.text;

public class Editable {
    private String text = "";

    public Editable() {}

    public Editable(String source) {
        if (source != null) {
            text = source;
        }
    }

    public int length() {
        return text.length();
    }

    public char charAt(int index) {
        return text.charAt(index);
    }

    public Editable append(String value) {
        if (value != null) {
            text = text.concat(value);
        }
        return this;
    }

    public Editable append(char value) {
        text = text.concat(String.valueOf(value));
        return this;
    }

    public Editable append(int value) {
        text = text.concat(String.valueOf(value));
        return this;
    }

    public void clear() {
        text = "";
    }

    public void delete(int start, int end) {
        if (start < 0) {
            start = 0;
        }
        if (end > text.length()) {
            end = text.length();
        }
        if (end <= start) {
            return;
        }
        text = text.substring(0, start).concat(text.substring(end));
    }

    public void insert(int where, String value) {
        if (value == null) {
            return;
        }
        if (where < 0) {
            where = 0;
        }
        if (where > text.length()) {
            where = text.length();
        }
        text = text.substring(0, where).concat(value).concat(text.substring(where));
    }

    public void replace(int start, int end, String value) {
        if (start < 0) {
            start = 0;
        }
        if (end > text.length()) {
            end = text.length();
        }
        if (end < start) {
            end = start;
        }
        String prefix = text.substring(0, start);
        String suffix = text.substring(end);
        String middle = value != null ? value : "";
        text = prefix.concat(middle).concat(suffix);
    }

    public String toString() {
        return text;
    }

    public android.text.Editable insert(int p0, java.lang.CharSequence p1) { return null; }
    public android.text.Editable replace(int p0, int p1, java.lang.CharSequence p2) { return null; }
    public static class Factory {
        public Factory() {}
        public android.text.Editable newEditable(java.lang.CharSequence p0) { return null; }
    }
}
