package android.text;

public class Html {
    private Html() {}

    public static Spanned fromHtml(String source) {
        return new SimpleSpanned(source != null ? strip(source) : "");
    }

    public static Spanned fromHtml(String source, int flags) {
        return fromHtml(source);
    }

    public static String toHtml(Spanned text) {
        return text != null ? text.toString() : "";
    }

    public static String escapeHtml(CharSequence text) {
        if (text == null) {
            return "";
        }
        StringBuilder sb = new StringBuilder();
        String s = text.toString();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '<') {
                sb.append("&lt;");
            } else if (c == '>') {
                sb.append("&gt;");
            } else if (c == '&') {
                sb.append("&amp;");
            } else if (c == '\'') {
                sb.append("&#39;");
            } else if (c == '"') {
                sb.append("&quot;");
            } else {
                sb.append(c);
            }
        }
        return sb.toString();
    }

    private static String strip(String s) {
        StringBuilder sb = new StringBuilder();
        boolean inTag = false;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '<') {
                inTag = true;
            } else if (c == '>') {
                inTag = false;
            } else if (!inTag) {
                sb.append(c);
            }
        }
        return decodeEntities(sb.toString());
    }

    private static String decodeEntities(String s) {
        StringBuilder sb = new StringBuilder();
        int i = 0;
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c == '&') {
                int semi = s.indexOf(';', i);
                if (semi > i && semi - i <= 10) {
                    String ent = s.substring(i + 1, semi);
                    String rep = entity(ent);
                    if (rep != null) {
                        sb.append(rep);
                        i = semi + 1;
                        continue;
                    }
                }
            }
            sb.append(c);
            i++;
        }
        return sb.toString();
    }

    private static String entity(String name) {
        if (name.equals("amp")) {
            return "&";
        } else if (name.equals("lt")) {
            return "<";
        } else if (name.equals("gt")) {
            return ">";
        } else if (name.equals("quot")) {
            return "\"";
        } else if (name.equals("apos") || name.equals("#39")) {
            return "'";
        } else if (name.equals("nbsp")) {
            return " ";
        } else if (name.startsWith("#x") || name.startsWith("#X")) {
            try {
                return String.valueOf((char) Integer.parseInt(name.substring(2), 16));
            } catch (RuntimeException e) {
                return null;
            }
        } else if (name.startsWith("#")) {
            try {
                return String.valueOf((char) Integer.parseInt(name.substring(1)));
            } catch (RuntimeException e) {
                return null;
            }
        }
        return null;
    }

    private static final class SimpleSpanned implements Spanned {
        private final String text;

        SimpleSpanned(String text) {
            this.text = text;
        }

        public int length() {
            return text.length();
        }

        public char charAt(int index) {
            return text.charAt(index);
        }

        public CharSequence subSequence(int start, int end) {
            return new SimpleSpanned(text.substring(start, end));
        }

        public String toString() {
            return text;
        }
    }
}
