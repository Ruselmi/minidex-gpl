package java.io;

public abstract class InputStream {
    public abstract int read() throws IOException;

    public int read(byte[] b) throws IOException {
        if (b == null) {
            throw new NullPointerException();
        }
        int n = 0;
        while (n < b.length) {
            int c = read();
            if (c < 0) {
                return n == 0 ? -1 : n;
            }
            b[n] = (byte) c;
            n++;
        }
        return n;
    }

    public int read(byte[] b, int off, int len) throws IOException {
        if (b == null) {
            throw new NullPointerException();
        }
        if (len == 0) {
            return 0;
        }
        int n = 0;
        while (n < len) {
            int c = read();
            if (c < 0) {
                return n == 0 ? -1 : n;
            }
            b[off + n] = (byte) c;
            n++;
        }
        return n;
    }

    public void close() throws IOException {
    }

    public int available() throws IOException {
        return 0;
    }

    public long skip(long n) throws IOException {
        long skipped = 0;
        while (skipped < n) {
            if (read() < 0) {
                break;
            }
            skipped++;
        }
        return skipped;
    }

    public void mark(int p0) {}
    public boolean markSupported() { return false; }
    public void reset() {}
}
