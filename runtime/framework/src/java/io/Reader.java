package java.io;

public abstract class Reader {
    public int read() throws IOException {
        return -1;
    }

    public int read(char[] cbuf) throws IOException {
        return -1;
    }

    public int read(char[] cbuf, int off, int len) throws IOException {
        return -1;
    }

    public void close() throws IOException {
    }
}
