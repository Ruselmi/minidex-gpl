package android.util;

import java.io.IOException;
import java.io.Reader;
import java.util.ArrayList;

public class JsonReader {
    private final Reader in;
    private final ArrayList<JsonToken> tokens = new ArrayList<JsonToken>();
    private final ArrayList<Object> values = new ArrayList<Object>();
    private int pos = 0;
    private boolean closed = false;

    public JsonReader(Reader in) {
        this.in = in;
        try {
            readAll();
        } catch (IOException e) {
            throw new IllegalStateException("failed to read json", e);
        }
    }

    private void readAll() throws IOException {
        StringBuilder sb = new StringBuilder();
        int rch;
        while ((rch = in.read()) != -1) {
            sb.append((char) rch);
        }
        String s = sb.toString();
        int i = 0;
        int len = s.length();
        int[] objStack = new int[64];
        int[] nameExpected = new int[64];
        int sp = 0;
        while (i < len) {
            char c = s.charAt(i);
            if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
                i++;
                continue;
            }
            if (c == '{') {
                tokens.add(JsonToken.BEGIN_OBJECT);
                values.add(null);
                objStack[sp] = 1;
                nameExpected[sp] = 1;
                sp++;
                i++;
            } else if (c == '}') {
                tokens.add(JsonToken.END_OBJECT);
                values.add(null);
                if (sp > 0) {
                    sp--;
                }
                if (sp > 0) {
                    setValueDone(objStack, nameExpected, sp);
                }
                i++;
            } else if (c == '[') {
                tokens.add(JsonToken.BEGIN_ARRAY);
                values.add(null);
                objStack[sp] = 0;
                nameExpected[sp] = 0;
                sp++;
                i++;
            } else if (c == ']') {
                tokens.add(JsonToken.END_ARRAY);
                values.add(null);
                if (sp > 0) {
                    sp--;
                }
                if (sp > 0) {
                    setValueDone(objStack, nameExpected, sp);
                }
                i++;
            } else if (c == ':' || c == ',') {
                i++;
            } else if (c == '"') {
                StringBuilder out = new StringBuilder();
                i++;
                while (i < len) {
                    char ch = s.charAt(i++);
                    if (ch == '"') {
                        break;
                    }
                    if (ch == '\\' && i < len) {
                        char e = s.charAt(i++);
                        if (e == 'n') {
                            out.append('\n');
                        } else if (e == 'r') {
                            out.append('\r');
                        } else if (e == 't') {
                            out.append('\t');
                        } else if (e == 'b') {
                            out.append('\b');
                        } else if (e == 'f') {
                            out.append('\f');
                        } else if (e == 'u' && i + 4 <= len) {
                            String hex = s.substring(i, i + 4);
                            i += 4;
                            out.append((char) Integer.parseInt(hex, 16));
                        } else {
                            out.append(e);
                        }
                    } else {
                        out.append(ch);
                    }
                }
                String str = out.toString();
                if (sp > 0 && objStack[sp - 1] == 1 && nameExpected[sp - 1] == 1) {
                    tokens.add(JsonToken.NAME);
                    values.add(str);
                    nameExpected[sp - 1] = 0;
                } else {
                    tokens.add(JsonToken.STRING);
                    values.add(str);
                    setValueDone(objStack, nameExpected, sp);
                }
            } else if (c == '-' || (c >= '0' && c <= '9')) {
                int start = i++;
                while (i < len) {
                    char ch = s.charAt(i);
                    if ((ch >= '0' && ch <= '9') || ch == '.' || ch == 'e' || ch == 'E'
                            || ch == '+' || ch == '-') {
                        i++;
                    } else {
                        break;
                    }
                }
                tokens.add(JsonToken.NUMBER);
                values.add(s.substring(start, i));
                setValueDone(objStack, nameExpected, sp);
            } else if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')) {
                int start = i;
                while (i < len) {
                    char ch = s.charAt(i);
                    if ((ch >= 'a' && ch <= 'z') || (ch >= 'A' && ch <= 'Z')) {
                        i++;
                    } else {
                        break;
                    }
                }
                String word = s.substring(start, i);
                if (word.equals("null")) {
                    tokens.add(JsonToken.NULL);
                    values.add(null);
                } else if (word.equals("true") || word.equals("false")) {
                    tokens.add(JsonToken.BOOLEAN);
                    values.add(Boolean.valueOf(word.equals("true")));
                } else {
                    tokens.add(JsonToken.STRING);
                    values.add(word);
                }
                setValueDone(objStack, nameExpected, sp);
            } else {
                i++;
            }
        }
        tokens.add(JsonToken.END_DOCUMENT);
        values.add(null);
    }

    private void setValueDone(int[] objStack, int[] nameExpected, int sp) {
        if (sp > 0 && objStack[sp - 1] == 1) {
            nameExpected[sp - 1] = 1;
        }
    }

    public JsonToken peek() {
        if (closed) {
            return JsonToken.END_DOCUMENT;
        }
        return tokens.get(pos);
    }

    public boolean hasNext() {
        JsonToken t = peek();
        return t != JsonToken.END_OBJECT && t != JsonToken.END_ARRAY && t != JsonToken.END_DOCUMENT;
    }

    public void beginObject() {
        expect(JsonToken.BEGIN_OBJECT);
        pos++;
    }

    public void endObject() {
        expect(JsonToken.END_OBJECT);
        pos++;
    }

    public void beginArray() {
        expect(JsonToken.BEGIN_ARRAY);
        pos++;
    }

    public void endArray() {
        expect(JsonToken.END_ARRAY);
        pos++;
    }

    public String nextName() {
        expect(JsonToken.NAME);
        return (String) values.get(pos++);
    }

    public String nextString() {
        JsonToken t = peek();
        Object v = values.get(pos);
        if (t == JsonToken.STRING || t == JsonToken.NUMBER || t == JsonToken.NAME) {
            pos++;
            return String.valueOf(v);
        }
        if (t == JsonToken.BOOLEAN) {
            pos++;
            return ((Boolean) v).booleanValue() ? "true" : "false";
        }
        if (t == JsonToken.NULL) {
            pos++;
            return "null";
        }
        throw new IllegalStateException("expected string but was " + t);
    }

    public int nextInt() {
        return (int) nextLong();
    }

    public long nextLong() {
        JsonToken t = peek();
        Object v = values.get(pos++);
        if (t == JsonToken.NUMBER || t == JsonToken.STRING) {
            String s = String.valueOf(v);
            int i = 0;
            boolean neg = false;
            if (i < s.length() && (s.charAt(i) == '-' || s.charAt(i) == '+')) {
                neg = s.charAt(i) == '-';
                i++;
            }
            long total = 0L;
            while (i < s.length()) {
                char c = s.charAt(i);
                if (c == '.' || c == 'e' || c == 'E') {
                    break;
                }
                if (c >= '0' && c <= '9') {
                    total = total * 10L + (long) (c - '0');
                }
                i++;
            }
            return neg ? -total : total;
        }
        throw new IllegalStateException("expected number but was " + t);
    }

    public double nextDouble() {
        JsonToken t = peek();
        Object v = values.get(pos++);
        if (t == JsonToken.NUMBER || t == JsonToken.STRING) {
            return parseDoubleText(String.valueOf(v));
        }
        throw new IllegalStateException("expected number but was " + t);
    }

    private static double parseDoubleText(String s) {
        int i = 0;
        boolean neg = false;
        if (i < s.length() && (s.charAt(i) == '-' || s.charAt(i) == '+')) {
            neg = s.charAt(i) == '-';
            i++;
        }
        long whole = 0L;
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c >= '0' && c <= '9') {
                whole = whole * 10L + (long) (c - '0');
                i++;
            } else {
                break;
            }
        }
        double result = (double) whole;
        if (i < s.length() && s.charAt(i) == '.') {
            i++;
            double scale = 0.1d;
            while (i < s.length()) {
                char c = s.charAt(i);
                if (c >= '0' && c <= '9') {
                    result += (double) (c - '0') * scale;
                    scale = scale * 0.1d;
                    i++;
                } else {
                    break;
                }
            }
        }
        if (i < s.length() && (s.charAt(i) == 'e' || s.charAt(i) == 'E')) {
            i++;
            boolean eneg = false;
            if (i < s.length() && (s.charAt(i) == '-' || s.charAt(i) == '+')) {
                eneg = s.charAt(i) == '-';
                i++;
            }
            int exp = 0;
            while (i < s.length()) {
                char c = s.charAt(i);
                if (c >= '0' && c <= '9') {
                    exp = exp * 10 + (c - '0');
                    i++;
                } else {
                    break;
                }
            }
            for (int k = 0; k < exp; k++) {
                result = eneg ? result / 10.0d : result * 10.0d;
            }
        }
        return neg ? -result : result;
    }

    public boolean nextBoolean() {
        expect(JsonToken.BOOLEAN);
        return ((Boolean) values.get(pos++)).booleanValue();
    }

    public void skipValue() {
        JsonToken t = peek();
        if (t == JsonToken.BEGIN_OBJECT || t == JsonToken.BEGIN_ARRAY) {
            int depth = 0;
            do {
                JsonToken cur = tokens.get(pos++);
                if (cur == JsonToken.BEGIN_OBJECT || cur == JsonToken.BEGIN_ARRAY) {
                    depth++;
                } else if (cur == JsonToken.END_OBJECT || cur == JsonToken.END_ARRAY) {
                    depth--;
                }
            } while (depth > 0 && pos < tokens.size());
        } else if (t != JsonToken.END_DOCUMENT) {
            pos++;
        }
    }

    public String getPath() {
        return "$";
    }

    public void close() {
        closed = true;
        pos = tokens.size() - 1;
        try {
            in.close();
        } catch (IOException e) {
            // ignore
        }
    }

    private void expect(JsonToken expected) {
        JsonToken t = peek();
        if (t != expected) {
            throw new IllegalStateException("expected " + expected + " but was " + t);
        }
    }
}
