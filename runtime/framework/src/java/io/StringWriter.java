package java.io;

public class StringWriter extends Writer {
    private final StringBuffer buf = new StringBuffer();

    public StringWriter() {
    }

    public void write(int c) {
        buf.append((char) c);
    }

    public void write(char[] cbuf, int off, int len) {
        for (int i = 0; i < len; i++) {
            buf.append(cbuf[off + i]);
        }
    }

    public void write(String str, int off, int len) {
        buf.append(str, off, off + len);
    }

    public void write(String str) {
        buf.append(str);
    }

    public String toString() {
        return buf.toString();
    }
}
