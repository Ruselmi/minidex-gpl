package java.io;

public class FileOutputStream extends OutputStream {
    public FileOutputStream(String name) throws FileNotFoundException {
    }

    public FileOutputStream(File file) throws FileNotFoundException {
    }

    public FileOutputStream(File file, boolean append) throws FileNotFoundException {
    }

    public void write(int b) throws IOException {
    }

    public void close() throws IOException {
    }

    public FileOutputStream(java.io.FileDescriptor p0) {}
    public java.nio.channels.FileChannel getChannel() { return null; }
}
