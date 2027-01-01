package java.io;

public class FileInputStream extends InputStream {
    public FileInputStream(String name) throws FileNotFoundException {
    }

    public FileInputStream(File file) throws FileNotFoundException {
    }

    public int read() throws IOException {
        return -1;
    }

    public int available() throws IOException {
        return 0;
    }

    public void close() throws IOException {
    }

    public FileInputStream(java.io.FileDescriptor p0) {}
    public java.nio.channels.FileChannel getChannel() { return null; }
    public java.io.FileDescriptor getFD() { return null; }
}
