package java.io;

public class StringReader extends Reader {
    private final String s;
    private int pos;

    public StringReader(String s) {
        this.s = s;
    }

    public int read() {
        return pos >= s.length() ? -1 : s.charAt(pos++);
    }

    public int read(char[] cbuf, int off, int len) {
        int n = 0;
        while (n < len && pos < s.length()) {
            cbuf[off + n] = s.charAt(pos++);
            n++;
        }
        return n == 0 ? -1 : n;
    }

    public void close() {
    }
}
