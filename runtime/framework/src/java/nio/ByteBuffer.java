package java.nio;

public class ByteBuffer extends Buffer {
    private final byte[] array;
    private final int offset;
    private final int capacity;
    private int position;
    private int limit;
    private int mark = -1;

    private ByteBuffer(byte[] array, int offset, int capacity) {
        super();
        this.array = array;
        this.offset = offset;
        this.capacity = capacity;
        this.limit = capacity;
    }

    public static ByteBuffer allocate(int capacity) {
        if (capacity < 0) {
            return null;
        }
        return new ByteBuffer(new byte[capacity], 0, capacity);
    }

    public static ByteBuffer wrap(byte[] array) {
        if (array == null) {
            return null;
        }
        return new ByteBuffer(array, 0, array.length);
    }

    public static ByteBuffer wrap(byte[] array, int offset, int length) {
        if (array == null || offset < 0 || length < 0 || offset + length > array.length) {
            return null;
        }
        return new ByteBuffer(array, offset, length);
    }

    public final int capacity() {
        return capacity;
    }

    public final int position() {
        return position;
    }

    public Buffer position(int newPosition) {
        if (newPosition >= 0 && newPosition <= limit) {
            position = newPosition;
            if (newPosition < mark) {
                mark = -1;
            }
        }
        return this;
    }

    public final int limit() {
        return limit;
    }

    public Buffer limit(int newLimit) {
        if (newLimit >= 0 && newLimit <= capacity) {
            limit = newLimit;
            if (position > limit) {
                position = limit;
            }
            if (mark > limit) {
                mark = -1;
            }
        }
        return this;
    }

    public final int remaining() {
        return limit - position;
    }

    public final boolean hasRemaining() {
        return position < limit;
    }

    public Buffer flip() {
        limit = position;
        position = 0;
        mark = -1;
        return this;
    }

    public Buffer clear() {
        limit = capacity;
        position = 0;
        mark = -1;
        return this;
    }

    public Buffer rewind() {
        position = 0;
        mark = -1;
        return this;
    }

    public Buffer mark() {
        mark = position;
        return this;
    }

    public Buffer reset() {
        if (mark >= 0) {
            position = mark;
        }
        return this;
    }

    public final byte[] array() {
        return array;
    }

    public final int arrayOffset() {
        return offset;
    }

    public final boolean hasArray() {
        return true;
    }

    public final byte get() {
        if (position >= limit) {
            return 0;
        }
        return array[offset + position++];
    }

    public final ByteBuffer put(byte b) {
        if (position >= limit) {
            return this;
        }
        array[offset + position++] = b;
        return this;
    }

    public final byte get(int index) {
        if (index < 0 || index >= limit) {
            return 0;
        }
        return array[offset + index];
    }

    public final ByteBuffer put(int index, byte b) {
        if (index >= 0 && index < limit) {
            array[offset + index] = b;
        }
        return this;
    }

    public final short getShort() {
        int hi = get() & 0xff;
        int lo = get() & 0xff;
        return (short) ((hi << 8) | lo);
    }

    public final ByteBuffer putShort(short value) {
        put((byte) ((value >> 8) & 0xff));
        put((byte) (value & 0xff));
        return this;
    }

    public final short getShort(int index) {
        int hi = get(index) & 0xff;
        int lo = get(index + 1) & 0xff;
        return (short) ((hi << 8) | lo);
    }

    public final ByteBuffer putShort(int index, short value) {
        put(index, (byte) ((value >> 8) & 0xff));
        put(index + 1, (byte) (value & 0xff));
        return this;
    }

    public final int getInt() {
        int b0 = get() & 0xff;
        int b1 = get() & 0xff;
        int b2 = get() & 0xff;
        int b3 = get() & 0xff;
        return (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
    }

    public final ByteBuffer putInt(int value) {
        put((byte) ((value >> 24) & 0xff));
        put((byte) ((value >> 16) & 0xff));
        put((byte) ((value >> 8) & 0xff));
        put((byte) (value & 0xff));
        return this;
    }

    public final int getInt(int index) {
        int b0 = get(index) & 0xff;
        int b1 = get(index + 1) & 0xff;
        int b2 = get(index + 2) & 0xff;
        int b3 = get(index + 3) & 0xff;
        return (b0 << 24) | (b1 << 16) | (b2 << 8) | b3;
    }

    public final ByteBuffer putInt(int index, int value) {
        put(index, (byte) ((value >> 24) & 0xff));
        put(index + 1, (byte) ((value >> 16) & 0xff));
        put(index + 2, (byte) ((value >> 8) & 0xff));
        put(index + 3, (byte) (value & 0xff));
        return this;
    }

    public final long getLong() {
        long hi = getInt() & 0xffffffffL;
        long lo = getInt() & 0xffffffffL;
        return (hi << 32) | lo;
    }

    public final ByteBuffer putLong(long value) {
        putInt((int) (value >> 32));
        putInt((int) (value & 0xffffffffL));
        return this;
    }

    public final ByteBuffer get(byte[] dst) {
        if (dst == null) {
            return this;
        }
        int n = dst.length < remaining() ? dst.length : remaining();
        for (int i = 0; i < n; i++) {
            dst[i] = get();
        }
        return this;
    }

    public final ByteBuffer get(byte[] dst, int dstOffset, int length) {
        if (dst == null) {
            return this;
        }
        for (int i = 0; i < length; i++) {
            dst[dstOffset + i] = get();
        }
        return this;
    }

    public final ByteBuffer put(byte[] src) {
        if (src == null) {
            return this;
        }
        int n = src.length < remaining() ? src.length : remaining();
        for (int i = 0; i < n; i++) {
            put(src[i]);
        }
        return this;
    }

    public final ByteBuffer put(byte[] src, int srcOffset, int length) {
        if (src == null) {
            return this;
        }
        for (int i = 0; i < length; i++) {
            put(src[srcOffset + i]);
        }
        return this;
    }

    public ByteBuffer duplicate() {
        ByteBuffer copy = new ByteBuffer(array, offset, capacity);
        copy.position = position;
        copy.limit = limit;
        copy.mark = mark;
        return copy;
    }

    public ByteBuffer slice() {
        ByteBuffer copy = new ByteBuffer(array, offset + position, remaining());
        copy.limit = copy.capacity;
        return copy;
    }

    public static java.nio.ByteBuffer allocateDirect(int p0) { return null; }
    public java.nio.FloatBuffer asFloatBuffer() { return null; }
    public java.nio.IntBuffer asIntBuffer() { return null; }
    public java.nio.ByteBuffer asReadOnlyBuffer() { return null; }
    public java.nio.ShortBuffer asShortBuffer() { return null; }
    public boolean equals(java.lang.Object p0) { return false; }
    public float getFloat(int p0) { return 0.0f; }
    public long getLong(int p0) { return 0L; }
    public boolean isDirect() { return false; }
    public java.nio.ByteOrder order() { return null; }
    public java.nio.ByteBuffer order(java.nio.ByteOrder p0) { return null; }
    public java.nio.ByteBuffer put(java.nio.ByteBuffer p0) { return null; }
    public java.nio.ByteBuffer putDouble(double p0) { return null; }
    public java.nio.ByteBuffer putFloat(float p0) { return null; }
}
