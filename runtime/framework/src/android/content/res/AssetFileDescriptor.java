package android.content.res;

public class AssetFileDescriptor {
    public static final long UNKNOWN_LENGTH = -1L;

    private android.os.ParcelFileDescriptor pfd;
    private java.io.FileDescriptor fd;
    private long startOffset;
    private long length = UNKNOWN_LENGTH;

    public AssetFileDescriptor() {}

    public AssetFileDescriptor(android.os.ParcelFileDescriptor fd, long startOffset, long length) {
        this.pfd = fd;
        this.startOffset = startOffset;
        this.length = length;
    }

    public AssetFileDescriptor(
            android.os.ParcelFileDescriptor fd, long startOffset, long length, android.os.Bundle extras) {
        this.pfd = fd;
        this.startOffset = startOffset;
        this.length = length;
    }

    public AssetFileDescriptor(java.io.FileDescriptor fd, long startOffset, long length) {
        this.fd = fd;
        this.startOffset = startOffset;
        this.length = length;
    }

    public long getLength() {
        return length;
    }

    public long getDeclaredLength() {
        return length;
    }

    public long getStartOffset() {
        return startOffset;
    }

    public java.io.FileInputStream createInputStream() throws java.io.IOException {
        if (fd != null) {
            return new java.io.FileInputStream(fd);
        }
        return null;
    }

    public void close() throws java.io.IOException {
        if (pfd != null) {
            pfd.close();
        }
    }

    public java.io.FileDescriptor getFileDescriptor() {
        if (fd != null) {
            return fd;
        }
        if (pfd != null) {
            return pfd.getFileDescriptor();
        }
        return null;
    }

    public android.os.ParcelFileDescriptor getParcelFileDescriptor() {
        return pfd;
    }
}
