package java.io;

public abstract class Writer {
    public void write(int c) throws IOException {
    }

    public void write(char[] cbuf) throws IOException {
    }

    public void write(char[] cbuf, int off, int len) throws IOException {
    }

    public void write(String str) throws IOException {
    }

    public void write(String str, int off, int len) throws IOException {
    }

    public void flush() throws IOException {
    }

    public void close() throws IOException {
    }

    public java.io.Writer append(char p0) { return null; }
    public java.io.Writer append(java.lang.CharSequence p0) { return null; }
}
