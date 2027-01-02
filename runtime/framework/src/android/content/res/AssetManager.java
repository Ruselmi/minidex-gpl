package android.content.res;

public class AssetManager {
    public static final int ACCESS_UNKNOWN = 0;
    public static final int ACCESS_RANDOM = 1;
    public static final int ACCESS_STREAMING = 2;
    public static final int ACCESS_BUFFER = 3;

    public AssetManager() {}

    public String[] list(String path) {
        return new String[0];
    }

    public String[] getLocales() {
        return new String[0];
    }

    public java.io.InputStream open(String fileName) throws java.io.IOException {
        return new java.io.ByteArrayInputStream(new byte[0]);
    }

    public java.io.InputStream open(String fileName, int accessMode) throws java.io.IOException {
        return open(fileName);
    }

    public AssetFileDescriptor openFd(String fileName) throws java.io.IOException {
        return new AssetFileDescriptor();
    }

    public AssetFileDescriptor openNonAssetFd(String fileName) throws java.io.IOException {
        return new AssetFileDescriptor();
    }

    public java.io.InputStream openNonAsset(String fileName) throws java.io.IOException {
        return open(fileName);
    }

    public void close() {}

    public static class AssetInputStream extends java.io.InputStream {
        public int getAssetInt() {
            return 0;
        }

        public int read() {
            return -1;
        }

        public int read(byte[] b) {
            return -1;
        }

        public int read(byte[] b, int off, int len) {
            return -1;
        }

        public long skip(long n) {
            return 0L;
        }

        public int available() {
            return 0;
        }

        public void close() {}

        public void mark(int readlimit) {}

        public void reset() {}

        public boolean markSupported() {
            return false;
        }
    }
}
