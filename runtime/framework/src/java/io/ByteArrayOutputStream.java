package java.io;

public class ByteArrayOutputStream extends OutputStream {
    private byte[] buf = new byte[32];
    private int count;

    public ByteArrayOutputStream() {
    }

    public ByteArrayOutputStream(int size) {
        if (size > 0) {
            buf = new byte[size];
        }
    }

    public void write(int b) {
        if (count == buf.length) {
            byte[] next = new byte[buf.length * 2];
            for (int i = 0; i < count; i++) {
                next[i] = buf[i];
            }
            buf = next;
        }
        buf[count] = (byte) b;
        count++;
    }

    public void write(byte[] b, int off, int len) {
        for (int i = 0; i < len; i++) {
            write(b[off + i]);
        }
    }

    public byte[] toByteArray() {
        byte[] out = new byte[count];
        for (int i = 0; i < count; i++) {
            out[i] = buf[i];
        }
        return out;
    }

    public int size() {
        return count;
    }

    public void reset() {
        count = 0;
    }

    public String toString() {
        return new String(toByteArray());
    }

    public java.lang.String toString(java.lang.String p0) { return null; }
}
