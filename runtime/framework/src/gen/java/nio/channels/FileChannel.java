package java.nio.channels;

public class FileChannel {
    public void force(boolean p0) {}
    public java.nio.channels.FileLock lock() { return null; }
    public java.nio.MappedByteBuffer map(java.nio.channels.FileChannel.MapMode p0, long p1, long p2) { return null; }
    public long position() { return 0L; }
    public java.nio.channels.FileChannel position(long p0) { return null; }
    public int read(java.nio.ByteBuffer p0) { return 0; }
    public long size() { return 0L; }
    public long transferTo(long p0, long p1, java.nio.channels.WritableByteChannel p2) { return 0L; }
    public java.nio.channels.FileChannel truncate(long p0) { return null; }
    public java.nio.channels.FileLock tryLock() { return null; }
    public int write(java.nio.ByteBuffer p0) { return 0; }
    public static class MapMode {
    }
}
