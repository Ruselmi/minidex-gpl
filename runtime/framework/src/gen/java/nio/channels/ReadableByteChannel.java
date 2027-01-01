package java.nio.channels;

public interface ReadableByteChannel {
    default int read(java.nio.ByteBuffer p0) { return 0; }
}
