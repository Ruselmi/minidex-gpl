package android.text;

public class Editable implements Spannable, CharSequence {
    private String text = "";
    private Object[] spanObjects = new Object[0];
    private int[] spanStarts = new int[0];
    private int[] spanEnds = new int[0];
    private int[] spanFlags = new int[0];

    public Editable() {}

    public Editable(String source) {
        if (source != null) {
            text = source;
        }
    }

    public Editable(CharSequence source) {
        if (source != null) {
            text = source.toString();
        }
    }

    public int length() {
        return text.length();
    }

    public char charAt(int index) {
        return text.charAt(index);
    }

    public CharSequence subSequence(int start, int end) {
        return new Editable(text.substring(start, end));
    }

    public Editable append(String value) {
        if (value != null) {
            text = text.concat(value);
        }
        return this;
    }

    public Editable append(CharSequence value) {
        if (value != null) {
            text = text.concat(value.toString());
        }
        return this;
    }

    public Editable append(CharSequence value, int start, int end) {
        if (value != null && start >= 0 && end >= start && end <= value.length()) {
            text = text.concat(value.subSequence(start, end).toString());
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
        spanObjects = new Object[0];
        spanStarts = new int[0];
        spanEnds = new int[0];
        spanFlags = new int[0];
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

    public Editable insert(int where, CharSequence value) {
        insert(where, value != null ? value.toString() : null);
        return this;
    }

    public Editable replace(int start, int end, CharSequence value) {
        replace(start, end, value != null ? value.toString() : null);
        return this;
    }

    public void setSpan(Object what, int start, int end, int flags) {
        removeSpan(what);
        int n = spanObjects.length;
        Object[] objects = new Object[n + 1];
        int[] starts = new int[n + 1];
        int[] ends = new int[n + 1];
        int[] flagsOut = new int[n + 1];
        for (int i = 0; i < n; i++) {
            objects[i] = spanObjects[i];
            starts[i] = spanStarts[i];
            ends[i] = spanEnds[i];
            flagsOut[i] = spanFlags[i];
        }
        objects[n] = what;
        starts[n] = start;
        ends[n] = end;
        flagsOut[n] = flags;
        spanObjects = objects;
        spanStarts = starts;
        spanEnds = ends;
        spanFlags = flagsOut;
    }

    public void removeSpan(Object what) {
        for (int i = 0; i < spanObjects.length; i++) {
            if (spanObjects[i] == what) {
                int n = spanObjects.length;
                Object[] objects = new Object[n - 1];
                int[] starts = new int[n - 1];
                int[] ends = new int[n - 1];
                int[] flagsOut = new int[n - 1];
                for (int j = 0; j < i; j++) {
                    objects[j] = spanObjects[j];
                    starts[j] = spanStarts[j];
                    ends[j] = spanEnds[j];
                    flagsOut[j] = spanFlags[j];
                }
                for (int j = i + 1; j < n; j++) {
                    objects[j - 1] = spanObjects[j];
                    starts[j - 1] = spanStarts[j];
                    ends[j - 1] = spanEnds[j];
                    flagsOut[j - 1] = spanFlags[j];
                }
                spanObjects = objects;
                spanStarts = starts;
                spanEnds = ends;
                spanFlags = flagsOut;
                return;
            }
        }
    }

    public int getSpanStart(Object what) {
        for (int i = 0; i < spanObjects.length; i++) {
            if (spanObjects[i] == what) {
                return spanStarts[i];
            }
        }
        return -1;
    }

    public int getSpanEnd(Object what) {
        for (int i = 0; i < spanObjects.length; i++) {
            if (spanObjects[i] == what) {
                return spanEnds[i];
            }
        }
        return -1;
    }

    public int getSpanFlags(Object what) {
        for (int i = 0; i < spanObjects.length; i++) {
            if (spanObjects[i] == what) {
                return spanFlags[i];
            }
        }
        return 0;
    }

    public java.lang.Object[] getSpans(int start, int end, Class kind) {
        int count = 0;
        for (int i = 0; i < spanObjects.length; i++) {
            if (matchesSpan(spanObjects[i], spanStarts[i], spanEnds[i], start, end, kind)) {
                count++;
            }
        }
        Object[] out = (Object[]) java.lang.reflect.Array.newInstance(
                kind != null ? kind : Object.class, count);
        int idx = 0;
        for (int i = 0; i < spanObjects.length; i++) {
            if (matchesSpan(spanObjects[i], spanStarts[i], spanEnds[i], start, end, kind)) {
                out[idx++] = spanObjects[i];
            }
        }
        return out;
    }

    public int nextSpanTransition(int start, int limit, Class kind) {
        int next = limit;
        for (int i = 0; i < spanObjects.length; i++) {
            if (kind != null && !kind.isInstance(spanObjects[i])) {
                continue;
            }
            int s = spanStarts[i];
            int e = spanEnds[i];
            if (s > start && s < next) {
                next = s;
            }
            if (e > start && e < next) {
                next = e;
            }
        }
        return next;
    }

    private static boolean matchesSpan(
            Object span, int spanStart, int spanEnd, int start, int end, Class kind) {
        if (kind != null && !kind.isInstance(span)) {
            return false;
        }
        if (spanStart > end || spanEnd < start) {
            return false;
        }
        return !(spanStart == spanEnd && (spanStart < start || spanStart > end));
    }

    public String toString() {
        return text;
    }

    public static class Factory {
        public Factory() {}

        public android.text.Editable newEditable(java.lang.CharSequence p0) {
            return new Editable(p0);
        }
    }
}
