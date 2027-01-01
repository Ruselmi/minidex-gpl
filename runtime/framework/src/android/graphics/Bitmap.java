package android.graphics;

public class Bitmap {
    public static final class Config {
        private final int bytesPerPixel;

        private Config(int bytesPerPixel) {
            this.bytesPerPixel = bytesPerPixel;
        }

        public int getBytesPerPixel() {
            return bytesPerPixel;
        }

        public static final Config ALPHA_8 = new Config(1);
        public static final Config RGB_565 = new Config(2);
        public static final Config ARGB_4444 = new Config(2);
        public static final Config ARGB_8888 = new Config(4);
    
    public static android.graphics.Bitmap.Config[] values() { return null; }
}

    private int width;
    private int height;
    private Config config;
    private int[] pixels;
    private boolean recycled;
    private boolean hasAlpha = true;
    private int density = 160;
    private boolean premultiplied = true;

    private Bitmap(int width, int height, Config config, int[] pixels) {
        this.width = width < 0 ? 0 : width;
        this.height = height < 0 ? 0 : height;
        this.config = config != null ? config : Config.ARGB_8888;
        if (pixels != null && pixels.length >= this.width * this.height) {
            this.pixels = pixels;
        } else {
            this.pixels = new int[this.width * this.height];
        }
    }

    public static Bitmap createBitmap(int width, int height, Config config) {
        return new Bitmap(width, height, config, null);
    }

    public static Bitmap createBitmap(int width, int height) {
        return createBitmap(width, height, Config.ARGB_8888);
    }

    public static Bitmap createBitmap(int[] colors, int width, int height, Config config) {
        if (colors == null) {
            colors = new int[width * height];
        }
        return new Bitmap(width, height, config, colors);
    }

    public static Bitmap createBitmap(int[] colors, int width, int height) {
        return createBitmap(colors, width, height, Config.ARGB_8888);
    }

    public static Bitmap createBitmap(Bitmap source) {
        if (source == null) {
            return null;
        }
        Bitmap out = new Bitmap(source.width, source.height, source.config, null);
        if (source.pixels != null) {
            int n = source.width * source.height;
            for (int i = 0; i < n && i < out.pixels.length && i < source.pixels.length; i++) {
                out.pixels[i] = source.pixels[i];
            }
        }
        return out;
    }

    public static Bitmap createBitmap(Bitmap source, int x, int y, int width, int height,
            Matrix matrix, boolean filter) {
        if (source == null || width <= 0 || height <= 0) {
            return null;
        }
        Bitmap out = new Bitmap(width, height, source.config, null);
        for (int row = 0; row < height; row++) {
            for (int col = 0; col < width; col++) {
                out.pixels[row * width + col] = source.getPixel(x + col, y + row);
            }
        }
        return out;
    }

    public static Bitmap createScaledBitmap(Bitmap source, int dstWidth, int dstHeight, boolean filter) {
        if (source == null || dstWidth <= 0 || dstHeight <= 0) {
            return null;
        }
        if (dstWidth == source.width && dstHeight == source.height) {
            return createBitmap(source);
        }
        Bitmap out = new Bitmap(dstWidth, dstHeight, source.config, null);
        for (int y = 0; y < dstHeight; y++) {
            int sy = (int) ((long) y * source.height / dstHeight);
            if (sy >= source.height) {
                sy = source.height - 1;
            }
            for (int x = 0; x < dstWidth; x++) {
                int sx = (int) ((long) x * source.width / dstWidth);
                if (sx >= source.width) {
                    sx = source.width - 1;
                }
                out.pixels[y * dstWidth + x] = source.getPixel(sx, sy);
            }
        }
        return out;
    }

    public Bitmap copy(Config config, boolean isMutable) {
        Bitmap out = createBitmap(this);
        if (out != null && config != null) {
            out.config = config;
        }
        return out;
    }

    public int getWidth() {
        return width;
    }

    public int width() {
        return width;
    }

    public int getHeight() {
        return height;
    }

    public int height() {
        return height;
    }

    public Config getConfig() {
        return config;
    }

    public boolean isMutable() {
        return true;
    }

    public boolean isRecycled() {
        return recycled;
    }

    public void recycle() {
        recycled = true;
    }

    public int getPixel(int x, int y) {
        if (x < 0 || y < 0 || x >= width || y >= height) {
            return 0;
        }
        return pixels[y * width + x];
    }

    public void setPixel(int x, int y, int color) {
        if (x < 0 || y < 0 || x >= width || y >= height) {
            return;
        }
        pixels[y * width + x] = color;
    }

    public void getPixels(int[] pixels, int offset, int stride, int x, int y, int width, int height) {
        if (pixels == null) {
            return;
        }
        for (int row = 0; row < height; row++) {
            int dst = offset + row * stride;
            for (int col = 0; col < width; col++) {
                if (dst + col < 0 || dst + col >= pixels.length) {
                    continue;
                }
                pixels[dst + col] = getPixel(x + col, y + row);
            }
        }
    }

    public void setPixels(int[] pixels, int offset, int stride, int x, int y, int width, int height) {
        if (pixels == null) {
            return;
        }
        for (int row = 0; row < height; row++) {
            int src = offset + row * stride;
            for (int col = 0; col < width; col++) {
                if (src + col < 0 || src + col >= pixels.length) {
                    continue;
                }
                setPixel(x + col, y + row, pixels[src + col]);
            }
        }
    }

    public void eraseColor(int color) {
        if (pixels == null) {
            return;
        }
        for (int i = 0; i < pixels.length; i++) {
            pixels[i] = color;
        }
    }

    public void reconfigure(int width, int height, Config config) {
        this.width = width < 0 ? 0 : width;
        this.height = height < 0 ? 0 : height;
        this.config = config != null ? config : Config.ARGB_8888;
        this.pixels = new int[this.width * this.height];
        this.recycled = false;
    }

    public int getRowBytes() {
        return width * config.getBytesPerPixel();
    }

    public int getAllocationByteCount() {
        return pixels == null ? 0 : pixels.length * 4;
    }

    public int getByteCount() {
        return getAllocationByteCount();
    }

    public boolean hasAlpha() {
        return hasAlpha;
    }

    public void setHasAlpha(boolean hasAlpha) {
        this.hasAlpha = hasAlpha;
    }

    public void setPremultiplied(boolean premultiplied) {
        this.premultiplied = premultiplied;
    }

    public boolean isPremultiplied() {
        return premultiplied;
    }

    public void setDensity(int density) {
        this.density = density;
    }

    public int getDensity() {
        return density;
    }

    public void prepareToDraw() {}

    public boolean compress(android.graphics.Bitmap.CompressFormat p0, int p1, java.io.OutputStream p2) { return false; }
    public static android.graphics.Bitmap createBitmap(android.graphics.Picture p0) { return null; }
    public static class CompressFormat {
    }
}
