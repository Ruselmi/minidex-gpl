package android.os;

public class ParcelFileDescriptor {
    public void close() {}
    public static android.os.ParcelFileDescriptor[] createPipe() { return null; }
    public static android.os.ParcelFileDescriptor dup(java.io.FileDescriptor p0) { return null; }
    public int getFd() { return 0; }
    public java.io.FileDescriptor getFileDescriptor() { return null; }
    public long getStatSize() { return 0L; }
    public static android.os.ParcelFileDescriptor open(java.io.File p0, int p1) { return null; }
    public static class AutoCloseInputStream {
        public AutoCloseInputStream(android.os.ParcelFileDescriptor p0) {}
    }
    public static class AutoCloseOutputStream {
        public AutoCloseOutputStream(android.os.ParcelFileDescriptor p0) {}
    }
}
