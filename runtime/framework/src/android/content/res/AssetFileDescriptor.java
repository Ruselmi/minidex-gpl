package android.content.res;

public class AssetFileDescriptor {
    public AssetFileDescriptor() {}

    public long getLength() {
        return -1L;
    }

    public long getStartOffset() {
        return 0L;
    }

    public java.io.FileInputStream createInputStream() throws java.io.IOException {
        return null;
    }

    public void close() throws java.io.IOException {}

    public java.io.FileDescriptor getFileDescriptor() { return null; }
    public android.os.ParcelFileDescriptor getParcelFileDescriptor() { return null; }
}
