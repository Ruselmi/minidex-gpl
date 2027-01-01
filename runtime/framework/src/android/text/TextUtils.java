package android.text;

import android.os.Parcel;
import android.os.Parcelable;

public class TextUtils {
    public static final class TruncateAt {
        public static final TruncateAt START = new TruncateAt("START");
        public static final TruncateAt MIDDLE = new TruncateAt("MIDDLE");
        public static final TruncateAt END = new TruncateAt("END");
        public static final TruncateAt MARQUEE = new TruncateAt("MARQUEE");

        private final String name;

        private TruncateAt(String name) {
            this.name = name;
        }

        public String name() {
            return name;
        }

        public String toString() {
            return name;
        }
    }

    public static final Parcelable.Creator<CharSequence> CHAR_SEQUENCE_CREATOR =
            new Parcelable.Creator<CharSequence>() {
                public CharSequence createFromParcel(Parcel source) {
                    return source != null ? source.readString() : null;
                }

                public CharSequence[] newArray(int size) {
                    return new CharSequence[size];
                }
            };

    public TextUtils() {}

    public static boolean isEmpty(String str) {
        return str == null || str.length() == 0;
    }

    public static boolean isEmpty(CharSequence str) {
        return str == null || str.length() == 0;
    }

    public static boolean equals(String a, String b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null) {
            return false;
        }
        return a.equals(b);
    }

    public static boolean equals(CharSequence a, CharSequence b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null) {
            return false;
        }
        int len = a.length();
        if (len != b.length()) {
            return false;
        }
        for (int i = 0; i < len; i++) {
            if (a.charAt(i) != b.charAt(i)) {
                return false;
            }
        }
        return true;
    }

    public static boolean equalsIgnoreCase(String a, String b) {
        if (a == b) {
            return true;
        }
        if (a == null || b == null) {
            return false;
        }
        return a.equalsIgnoreCase(b);
    }

    public static String join(CharSequence delimiter, Iterable tokens) {
        if (tokens == null) {
            return "";
        }
        if (delimiter == null) {
            delimiter = "";
        }
        StringBuilder sb = new StringBuilder();
        boolean first = true;
        for (Object token : tokens) {
            if (!first) {
                sb.append(delimiter.toString());
            }
            first = false;
            sb.append(token);
        }
        return sb.toString();
    }

    public static String join(CharSequence delimiter, Object[] tokens) {
        if (tokens == null) {
            return "";
        }
        if (delimiter == null) {
            delimiter = "";
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < tokens.length; i++) {
            if (i > 0) {
                sb.append(delimiter.toString());
            }
            sb.append(tokens[i]);
        }
        return sb.toString();
    }

    public static int getTrimmedLength(CharSequence s) {
        if (s == null) {
            return 0;
        }
        int len = s.length();
        int start = 0;
        while (start < len && s.charAt(start) <= ' ') {
            start++;
        }
        int end = len;
        while (end > start && s.charAt(end - 1) <= ' ') {
            end--;
        }
        return end - start;
    }

    public static CharSequence concat(CharSequence... text) {
        if (text == null) {
            return "";
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < text.length; i++) {
            if (text[i] != null) {
                sb.append(text[i].toString());
            }
        }
        return sb.toString();
    }

    public static String substring(CharSequence source, int start, int end) {
        if (source == null) {
            return "";
        }
        if (start < 0) {
            start = 0;
        }
        if (end > source.length()) {
            end = source.length();
        }
        if (end < start) {
            end = start;
        }
        return slice(source, start, end);
    }

    private static String slice(CharSequence text, int start, int end) {
        StringBuilder sb = new StringBuilder();
        for (int i = start; i < end; i++) {
            sb.append(text.charAt(i));
        }
        return sb.toString();
    }

    public static String[] split(String text, String expression) {
        if (text == null) {
            return null;
        }
        if (expression == null || expression.length() == 0) {
            return new String[] { text };
        }
        java.util.ArrayList<String> out = new java.util.ArrayList<String>();
        int start = 0;
        int idx;
        while ((idx = text.indexOf(expression, start)) >= 0) {
            out.add(text.substring(start, idx));
            start = idx + expression.length();
        }
        out.add(text.substring(start));
        String[] arr = new String[out.size()];
        for (int i = 0; i < arr.length; i++) {
            arr[i] = out.get(i);
        }
        return arr;
    }

    public static void writeToParcel(CharSequence cs, Parcel p, int parcelableFlags) {
        if (p != null) {
            p.writeString(cs != null ? cs.toString() : null);
        }
    }

    public static CharSequence ellipsize(
            CharSequence text, android.text.TextPaint p, float avail, TruncateAt where) {
        if (text == null) {
            return null;
        }
        if (p == null) {
            return text;
        }
        if (p.measureText(text.toString()) <= avail) {
            return text;
        }
        int len = text.length();
        int keep = (int) (avail / (p.getTextSize() > 0f ? p.getTextSize() : 1f));
        if (keep <= 0) {
            return "";
        }
        if (keep >= len) {
            return text;
        }
        if (where == TruncateAt.START) {
            return "..." + slice(text, len - keep, len);
        }
        if (where == TruncateAt.MIDDLE) {
            int half = keep / 2;
            return slice(text, 0, half) + "..."
                    + slice(text, len - (keep - half), len);
        }
        return slice(text, 0, keep) + "...";
    }

    public static int getLayoutDirectionFromLocale(java.util.Locale locale) {
        return 0;
    }

    public static boolean isDigitsOnly(CharSequence str) {
        if (str == null) {
            return false;
        }
        for (int i = 0; i < str.length(); i++) {
            char c = str.charAt(i);
            if (c < '0' || c > '9') {
                return false;
            }
        }
        return true;
    }

    public static String htmlEncode(String s) {
        if (s == null) {
            return null;
        }
        StringBuilder sb = new StringBuilder(s.length());
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '&') {
                sb.append("&amp;");
            } else if (c == '<') {
                sb.append("&lt;");
            } else if (c == '>') {
                sb.append("&gt;");
            } else if (c == '"') {
                sb.append("&quot;");
            } else if (c == '\'') {
                sb.append("&#39;");
            } else {
                sb.append(c);
            }
        }
        return sb.toString();
    }
}
