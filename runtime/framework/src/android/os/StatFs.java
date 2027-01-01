package android.os;

public class StatFs {
    private static final long BLOCK_SIZE = 4096L;
    private static final long BLOCK_COUNT = 4194304L;
    private static final long AVAILABLE_BLOCKS = 1048576L;

    private final String path;

    public StatFs(String path) {
        this.path = path;
    }

    public void restat(String path) {}

    public long getBlockSizeLong() {
        return BLOCK_SIZE;
    }

    public int getBlockSize() {
        return (int) BLOCK_SIZE;
    }

    public long getBlockCountLong() {
        return BLOCK_COUNT;
    }

    public int getBlockCount() {
        return (int) BLOCK_COUNT;
    }

    public long getAvailableBlocksLong() {
        return AVAILABLE_BLOCKS;
    }

    public int getAvailableBlocks() {
        return (int) AVAILABLE_BLOCKS;
    }

    public long getFreeBytes() {
        return AVAILABLE_BLOCKS * BLOCK_SIZE;
    }

    public long getAvailableBytes() {
        return AVAILABLE_BLOCKS * BLOCK_SIZE;
    }

    public long getTotalBytes() {
        return BLOCK_COUNT * BLOCK_SIZE;
    }
}
