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

    public java.io.InputStream open(String fileName) throws java.io.IOException {
        return null;
    }

    public java.io.InputStream open(String fileName, int accessMode) throws java.io.IOException {
        return null;
    }

    public void close() {}

    public android.content.res.AssetFileDescriptor openFd(java.lang.String p0) { return null; }
    public static class AssetInputStream {
    }
}
