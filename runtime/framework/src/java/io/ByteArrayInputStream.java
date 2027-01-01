package java.io;

public class ByteArrayInputStream extends InputStream {
    private final byte[] buf;
    private int pos;
    private final int count;

    public ByteArrayInputStream(byte[] buf) {
        this.buf = buf;
        this.pos = 0;
        this.count = buf.length;
    }

    public ByteArrayInputStream(byte[] buf, int offset, int length) {
        this.buf = buf;
        this.pos = offset;
        this.count = offset + length;
    }

    public int read() {
        return pos >= count ? -1 : (buf[pos++] & 0xff);
    }

    public int available() {
        return count - pos;
    }

    public long skip(long n) {
        long k = n;
        if (pos + k > count) {
            k = count - pos;
        }
        if (k < 0) {
            return 0;
        }
        pos += (int) k;
        return k;
    }
}
