package android.graphics;

import java.io.ByteArrayOutputStream;
import java.io.FileInputStream;
import java.io.InputStream;

public class BitmapFactory {
    public static Bitmap decodeByteArray(byte[] data, int offset, int length) {
        return decodeByteArray(data, offset, length, null);
    }

    public static Bitmap decodeByteArray(byte[] data, int offset, int length, Options opts) {
        if (data == null || offset < 0 || length <= 0 || offset + length > data.length) {
            return null;
        }
        if (isPng(data, offset, length)) {
            return decodePng(data, offset, length, opts);
        }
        if (isBmp(data, offset, length)) {
            return decodeBmp(data, offset, length, opts);
        }
        return null;
    }

    public static Bitmap decodeFile(String pathName) {
        return decodeFile(pathName, null);
    }

    public static Bitmap decodeFile(String pathName, Options opts) {
        if (pathName == null) {
            return null;
        }
        FileInputStream in = null;
        try {
            in = new FileInputStream(pathName);
            byte[] data = readAll(in);
            return decodeByteArray(data, 0, data.length, opts);
        } catch (Throwable t) {
            return null;
        } finally {
            if (in != null) {
                try {
                    in.close();
                } catch (Throwable ignored) {
                }
            }
        }
    }

    public static Bitmap decodeFileDescriptor(java.io.FileDescriptor fd) {
        return decodeFileDescriptor(fd, null, null);
    }

    public static Bitmap decodeFileDescriptor(java.io.FileDescriptor fd, Rect outPadding,
            Options opts) {
        if (fd == null) {
            return null;
        }
        FileInputStream in = null;
        try {
            in = new FileInputStream(fd);
            byte[] data = readAll(in);
            return decodeByteArray(data, 0, data.length, opts);
        } catch (Throwable t) {
            return null;
        }
    }

    public static Bitmap decodeResource(android.content.res.Resources res, int id) {
        return decodeResource(res, id, null);
    }

    public static Bitmap decodeResource(android.content.res.Resources res, int id, Options opts) {
        return decodeResourceStream(res, null, openResource(res, id), null, opts);
    }

    public static Bitmap decodeResourceStream(
            android.content.res.Resources res,
            android.util.TypedValue value,
            java.io.InputStream is,
            Rect pad,
            Options opts) {
        if (is == null) {
            return null;
        }
        try {
            byte[] data = readAll(is);
            return decodeByteArray(data, 0, data.length, opts);
        } catch (Throwable t) {
            return null;
        }
    }

    public static Bitmap decodeStream(java.io.InputStream is) {
        return decodeStream(is, null, null);
    }

    public static Bitmap decodeStream(java.io.InputStream is, Rect outPadding, Options opts) {
        if (is == null) {
            return null;
        }
        try {
            byte[] data = readAll(is);
            return decodeByteArray(data, 0, data.length, opts);
        } catch (Throwable t) {
            return null;
        }
    }

    private static InputStream openResource(android.content.res.Resources res, int id) {
        if (res == null) {
            return null;
        }
        try {
            return res.openRawResource(id);
        } catch (Throwable t) {
            return null;
        }
    }

    private static byte[] readAll(InputStream in) throws java.io.IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[4096];
        int n;
        while ((n = in.read(buf)) > 0) {
            out.write(buf, 0, n);
        }
        return out.toByteArray();
    }

    private static boolean isPng(byte[] data, int offset, int length) {
        if (length < 8) {
            return false;
        }
        byte[] magic = new byte[] { (byte) 137, 80, 78, 71, 13, 10, 26, 10 };
        for (int i = 0; i < 8; i++) {
            if (data[offset + i] != magic[i]) {
                return false;
            }
        }
        return true;
    }

    private static boolean isBmp(byte[] data, int offset, int length) {
        return length >= 26 && data[offset] == 'B' && data[offset + 1] == 'M';
    }

    private static int readIntBE(byte[] data, int pos) {
        return ((data[pos] & 0xFF) << 24) | ((data[pos + 1] & 0xFF) << 16)
                | ((data[pos + 2] & 0xFF) << 8) | (data[pos + 3] & 0xFF);
    }

    private static int readIntLE(byte[] data, int pos) {
        return (data[pos] & 0xFF) | ((data[pos + 1] & 0xFF) << 8)
                | ((data[pos + 2] & 0xFF) << 16) | ((data[pos + 3] & 0xFF) << 24);
    }

    private static int readShortLE(byte[] data, int pos) {
        return (data[pos] & 0xFF) | ((data[pos + 1] & 0xFF) << 8);
    }

    private static boolean chunkEquals(byte[] data, int pos, String type) {
        for (int i = 0; i < 4; i++) {
            if ((char) (data[pos + i] & 0xFF) != type.charAt(i)) {
                return false;
            }
        }
        return true;
    }

    private static Bitmap decodePng(byte[] data, int offset, int length, Options opts) {
        int end = offset + length;
        int pos = offset + 8;
        int width = 0;
        int height = 0;
        int bitDepth = 8;
        int colorType = 6;
        int interlace = 0;
        boolean headerSeen = false;
        boolean hasTrns = false;
        int trnsKeyR = -1;
        int trnsKeyG = -1;
        int trnsKeyB = -1;
        int[] palette = null;
        int[] paletteAlpha = null;
        ByteArrayOutputStream idat = new ByteArrayOutputStream();
        while (pos + 8 <= end) {
            int chunkLen = readIntBE(data, pos);
            if (chunkLen < 0 || pos + 12 + chunkLen > end) {
                break;
            }
            int dataStart = pos + 8;
            if (chunkEquals(data, pos + 4, "IHDR") && chunkLen >= 13) {
                width = readIntBE(data, dataStart);
                height = readIntBE(data, dataStart + 4);
                bitDepth = data[dataStart + 8] & 0xFF;
                colorType = data[dataStart + 9] & 0xFF;
                int compression = data[dataStart + 10] & 0xFF;
                int filter = data[dataStart + 11] & 0xFF;
                interlace = data[dataStart + 12] & 0xFF;
                headerSeen = compression == 0 && filter == 0;
            } else if (chunkEquals(data, pos + 4, "PLTE")) {
                int entries = chunkLen / 3;
                palette = new int[entries];
                paletteAlpha = new int[entries];
                for (int i = 0; i < entries; i++) {
                    int r = data[dataStart + i * 3] & 0xFF;
                    int g = data[dataStart + i * 3 + 1] & 0xFF;
                    int b = data[dataStart + i * 3 + 2] & 0xFF;
                    palette[i] = 0xFF000000 | (r << 16) | (g << 8) | b;
                    paletteAlpha[i] = 255;
                }
            } else if (chunkEquals(data, pos + 4, "tRNS")) {
                hasTrns = true;
                if (colorType == 3 && palette != null) {
                    int entries = chunkLen < palette.length ? chunkLen : palette.length;
                    for (int i = 0; i < entries; i++) {
                        paletteAlpha[i] = data[dataStart + i] & 0xFF;
                    }
                } else if (colorType == 0 && chunkLen >= 2) {
                    int g = ((data[dataStart] & 0xFF) << 8) | (data[dataStart + 1] & 0xFF);
                    trnsKeyR = g;
                    trnsKeyG = g;
                    trnsKeyB = g;
                } else if (colorType == 2 && chunkLen >= 6) {
                    trnsKeyR = ((data[dataStart] & 0xFF) << 8) | (data[dataStart + 1] & 0xFF);
                    trnsKeyG = ((data[dataStart + 2] & 0xFF) << 8) | (data[dataStart + 3] & 0xFF);
                    trnsKeyB = ((data[dataStart + 4] & 0xFF) << 8) | (data[dataStart + 5] & 0xFF);
                }
            } else if (chunkEquals(data, pos + 4, "IDAT")) {
                idat.write(data, dataStart, chunkLen);
            } else if (chunkEquals(data, pos + 4, "IEND")) {
                break;
            }
            pos = dataStart + chunkLen + 4;
        }
        if (!headerSeen || width <= 0 || height <= 0) {
            return null;
        }
        if (interlace != 0) {
            return null;
        }
        if (opts != null && opts.inJustDecodeBounds) {
            opts.outWidth = width;
            opts.outHeight = height;
            opts.outMimeType = "image/png";
            return null;
        }
        int channels;
        switch (colorType) {
            case 0:
                channels = 1;
                break;
            case 2:
                channels = 3;
                break;
            case 3:
                channels = 1;
                break;
            case 4:
                channels = 2;
                break;
            case 6:
                channels = 4;
                break;
            default:
                return null;
        }
        if (bitDepth != 1 && bitDepth != 2 && bitDepth != 4 && bitDepth != 8 && bitDepth != 16) {
            return null;
        }
        if (colorType == 3 && palette == null) {
            return null;
        }
        byte[] compressed = idat.toByteArray();
        byte[] raw;
        try {
            raw = inflateZlib(compressed, compressed.length);
        } catch (Throwable t) {
            return null;
        }
        int bitsPerPixel = channels * bitDepth;
        int rowBytes = (width * bitsPerPixel + 7) / 8;
        int bpp = (bitsPerPixel + 7) / 8;
        if (bpp < 1) {
            bpp = 1;
        }
        if (raw.length < height * (rowBytes + 1)) {
            return null;
        }
        byte[] prev = new byte[rowBytes];
        byte[] cur = new byte[rowBytes];
        int[] pixels = new int[width * height];
        int rawPos = 0;
        for (int y = 0; y < height; y++) {
            int filter = raw[rawPos++] & 0xFF;
            for (int i = 0; i < rowBytes; i++) {
                cur[i] = raw[rawPos++];
            }
            unfilter(filter, cur, prev, bpp);
            for (int x = 0; x < width; x++) {
                int r;
                int g;
                int b;
                int a = 255;
                if (colorType == 3) {
                    int idx = sample(cur, bitDepth, x);
                    if (idx < 0 || idx >= palette.length) {
                        pixels[y * width + x] = 0;
                        continue;
                    }
                    int base = palette[idx];
                    r = (base >> 16) & 0xFF;
                    g = (base >> 8) & 0xFF;
                    b = base & 0xFF;
                    a = paletteAlpha[idx];
                } else if (colorType == 0) {
                    int v = sample16(cur, bitDepth, x, 0, channels);
                    if (bitDepth < 8) {
                        v = v * 255 / ((1 << bitDepth) - 1);
                    } else if (bitDepth == 16) {
                        v = v >> 8;
                    }
                    if (hasTrns && v == trnsKeyR) {
                        a = 0;
                    }
                    r = v;
                    g = v;
                    b = v;
                } else if (colorType == 2) {
                    int rv = sample16(cur, bitDepth, x, 0, channels);
                    int gv = sample16(cur, bitDepth, x, 1, channels);
                    int bv = sample16(cur, bitDepth, x, 2, channels);
                    if (bitDepth == 16) {
                        rv = rv >> 8;
                        gv = gv >> 8;
                        bv = bv >> 8;
                    }
                    if (hasTrns && rv == trnsKeyR && gv == trnsKeyG && bv == trnsKeyB) {
                        a = 0;
                    }
                    r = rv;
                    g = gv;
                    b = bv;
                } else if (colorType == 4) {
                    int gv = sample16(cur, bitDepth, x, 0, channels);
                    int av = sample16(cur, bitDepth, x, 1, channels);
                    if (bitDepth == 16) {
                        gv = gv >> 8;
                        av = av >> 8;
                    }
                    r = gv;
                    g = gv;
                    b = gv;
                    a = av;
                } else {
                    int rv = sample16(cur, bitDepth, x, 0, channels);
                    int gv = sample16(cur, bitDepth, x, 1, channels);
                    int bv = sample16(cur, bitDepth, x, 2, channels);
                    int av = sample16(cur, bitDepth, x, 3, channels);
                    if (bitDepth == 16) {
                        rv = rv >> 8;
                        gv = gv >> 8;
                        bv = bv >> 8;
                        av = av >> 8;
                    }
                    r = rv;
                    g = gv;
                    b = bv;
                    a = av;
                }
                pixels[y * width + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
            byte[] tmp = prev;
            prev = cur;
            cur = tmp;
        }
        int sampleSize = opts == null || opts.inSampleSize < 1 ? 1 : opts.inSampleSize;
        int outW = width;
        int outH = height;
        int[] outPixels = pixels;
        if (sampleSize > 1) {
            outW = (width + sampleSize - 1) / sampleSize;
            outH = (height + sampleSize - 1) / sampleSize;
            if (outW <= 0) outW = 1;
            if (outH <= 0) outH = 1;
            outPixels = new int[outW * outH];
            for (int y = 0; y < outH; y++) {
                int sy = y * sampleSize;
                if (sy >= height) sy = height - 1;
                for (int x = 0; x < outW; x++) {
                    int sx = x * sampleSize;
                    if (sx >= width) sx = width - 1;
                    outPixels[y * outW + x] = pixels[sy * width + sx];
                }
            }
        }
        if (opts != null) {
            opts.outWidth = outW;
            opts.outHeight = outH;
            opts.outMimeType = "image/png";
        }
        return Bitmap.createBitmap(outPixels, outW, outH, Bitmap.Config.ARGB_8888);
    }

    private static void unfilter(int filter, byte[] cur, byte[] prev, int bpp) {
        int n = cur.length;
        switch (filter) {
            case 0:
                break;
            case 1:
                for (int i = bpp; i < n; i++) {
                    cur[i] = (byte) ((cur[i] & 0xFF) + (cur[i - bpp] & 0xFF));
                }
                break;
            case 2:
                for (int i = 0; i < n; i++) {
                    cur[i] = (byte) ((cur[i] & 0xFF) + (prev[i] & 0xFF));
                }
                break;
            case 3:
                for (int i = 0; i < n; i++) {
                    int left = i >= bpp ? (cur[i - bpp] & 0xFF) : 0;
                    int up = prev[i] & 0xFF;
                    cur[i] = (byte) ((cur[i] & 0xFF) + ((left + up) >> 1));
                }
                break;
            case 4:
                for (int i = 0; i < n; i++) {
                    int a = i >= bpp ? (cur[i - bpp] & 0xFF) : 0;
                    int b = prev[i] & 0xFF;
                    int c = i >= bpp ? (prev[i - bpp] & 0xFF) : 0;
                    int p = a + b - c;
                    int pa = p > a ? p - a : a - p;
                    int pb = p > b ? p - b : b - p;
                    int pc = p > c ? p - c : c - p;
                    int pred;
                    if (pa <= pb && pa <= pc) {
                        pred = a;
                    } else if (pb <= pc) {
                        pred = b;
                    } else {
                        pred = c;
                    }
                    cur[i] = (byte) ((cur[i] & 0xFF) + pred);
                }
                break;
            default:
                break;
        }
    }

    private static int sample(byte[] row, int bitDepth, int x) {
        return sample16(row, bitDepth, x, 0, 1);
    }

    private static int sample16(byte[] row, int bitDepth, int x, int channel, int channels) {
        if (bitDepth == 8) {
            int idx = x * channels + channel;
            return idx < row.length ? (row[idx] & 0xFF) : 0;
        }
        if (bitDepth == 16) {
            int idx = (x * channels + channel) * 2;
            if (idx + 1 >= row.length) {
                return 0;
            }
            return ((row[idx] & 0xFF) << 8) | (row[idx + 1] & 0xFF);
        }
        int bitPos = (x * channels + channel) * bitDepth;
        int byteIdx = bitPos / 8;
        int shift = 8 - bitDepth - (bitPos % 8);
        if (byteIdx >= row.length) {
            return 0;
        }
        int value = (row[byteIdx] & 0xFF) >> shift;
        value &= (1 << bitDepth) - 1;
        return value;
    }

    private static Bitmap decodeBmp(byte[] data, int offset, int length, Options opts) {
        if (length < 54) {
            return null;
        }
        int dataOffset = readIntLE(data, offset + 10);
        int headerSize = readIntLE(data, offset + 14);
        int width = readIntLE(data, offset + 18);
        int height = readIntLE(data, offset + 22);
        int planes = readShortLE(data, offset + 26);
        int bpp = readShortLE(data, offset + 28);
        int compression = readIntLE(data, offset + 30);
        boolean topDown = height < 0;
        if (height < 0) {
            height = -height;
        }
        if (width <= 0 || height <= 0 || planes != 1 || compression != 0) {
            return null;
        }
        if (bpp != 24 && bpp != 32) {
            return null;
        }
        if (opts != null && opts.inJustDecodeBounds) {
            opts.outWidth = width;
            opts.outHeight = height;
            opts.outMimeType = "image/bmp";
            return null;
        }
        int rowStride = ((width * bpp + 31) / 32) * 4;
        if (dataOffset < 0 || offset + dataOffset + rowStride * height > offset + length) {
            return null;
        }
        int[] pixels = new int[width * height];
        for (int y = 0; y < height; y++) {
            int srcRow = topDown ? y : (height - 1 - y);
            int rowStart = offset + dataOffset + srcRow * rowStride;
            for (int x = 0; x < width; x++) {
                int p = rowStart + x * (bpp / 8);
                int b = data[p] & 0xFF;
                int g = data[p + 1] & 0xFF;
                int r = data[p + 2] & 0xFF;
                int a = bpp == 32 ? (data[p + 3] & 0xFF) : 255;
                if (bpp == 32 && a == 0) {
                    a = 255;
                }
                pixels[y * width + x] = (a << 24) | (r << 16) | (g << 8) | b;
            }
        }
        int sampleSize = opts == null || opts.inSampleSize < 1 ? 1 : opts.inSampleSize;
        int outW = width;
        int outH = height;
        int[] outPixels = pixels;
        if (sampleSize > 1) {
            outW = (width + sampleSize - 1) / sampleSize;
            outH = (height + sampleSize - 1) / sampleSize;
            if (outW <= 0) outW = 1;
            if (outH <= 0) outH = 1;
            outPixels = new int[outW * outH];
            for (int y = 0; y < outH; y++) {
                int sy = y * sampleSize;
                if (sy >= height) sy = height - 1;
                for (int x = 0; x < outW; x++) {
                    int sx = x * sampleSize;
                    if (sx >= width) sx = width - 1;
                    outPixels[y * outW + x] = pixels[sy * width + sx];
                }
            }
        }
        if (opts != null) {
            opts.outWidth = outW;
            opts.outHeight = outH;
            opts.outMimeType = "image/bmp";
        }
        return Bitmap.createBitmap(outPixels, outW, outH, Bitmap.Config.ARGB_8888);
    }

    // ---- Minimal pure-Java zlib/DEFLATE decoder ----

    private static final byte[] INFLATE_ORDER = new byte[] {
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15
    };
    private static final int[] LENGTH_BASE = new int[] {
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
        35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258
    };
    private static final int[] LENGTH_EXTRA = new int[] {
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
        3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0
    };
    private static final int[] DIST_BASE = new int[] {
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
        257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289,
        16385, 24577
    };
    private static final int[] DIST_EXTRA = new int[] {
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
        7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13
    };

    private static final class BitReader {
        final byte[] data;
        int pos;
        int bitBuf;
        int bitCount;

        BitReader(byte[] data, int start, int length) {
            this.data = data;
            this.pos = start;
        }

        int readBit() {
            if (bitCount == 0) {
                if (pos >= data.length) {
                    return -1;
                }
                bitBuf = data[pos++] & 0xFF;
                bitCount = 8;
            }
            int bit = bitBuf & 1;
            bitBuf >>= 1;
            bitCount--;
            return bit;
        }

        int readBits(int n) {
            int value = 0;
            for (int i = 0; i < n; i++) {
                int b = readBit();
                if (b < 0) {
                    return value;
                }
                value |= b << i;
            }
            return value;
        }

        void alignToByte() {
            bitCount = 0;
        }

        int readByte() {
            if (pos >= data.length) {
                return -1;
            }
            return data[pos++] & 0xFF;
        }
    }

    private static final class Huffman {
        final int[] counts;
        final int[] symbols;
        final int maxLen;

        Huffman(int[] lengths, int count) {
            int max = 0;
            for (int i = 0; i < count; i++) {
                if (lengths[i] > max) {
                    max = lengths[i];
                }
            }
            maxLen = max;
            counts = new int[max + 1];
            for (int i = 0; i < count; i++) {
                if (lengths[i] > 0) {
                    counts[lengths[i]]++;
                }
            }
            int[] offsets = new int[max + 1];
            int total = 0;
            for (int len = 1; len <= max; len++) {
                offsets[len] = total;
                total += counts[len];
            }
            symbols = new int[total];
            int[] next = new int[max + 1];
            for (int i = 0; i <= max; i++) {
                next[i] = offsets[i];
            }
            for (int sym = 0; sym < count; sym++) {
                int len = lengths[sym];
                if (len > 0) {
                    symbols[next[len]++] = sym;
                }
            }
        }

        int decode(BitReader br) {
            int code = 0;
            int first = 0;
            int index = 0;
            for (int len = 1; len <= maxLen; len++) {
                int bit = br.readBit();
                if (bit < 0) {
                    return -1;
                }
                code |= bit;
                int count = len < counts.length ? counts[len] : 0;
                if (code - first < count) {
                    return symbols[index + (code - first)];
                }
                index += count;
                first = (first + count) << 1;
                code <<= 1;
            }
            return -1;
        }
    }

    private static final class OutBuffer {
        byte[] data;
        int len;

        OutBuffer(int initial) {
            data = new byte[initial < 64 ? 64 : initial];
            len = 0;
        }

        void ensure() {
            if (len == data.length) {
                byte[] next = new byte[data.length * 2];
                for (int i = 0; i < len; i++) {
                    next[i] = data[i];
                }
                data = next;
            }
        }

        void write(int b) {
            ensure();
            data[len++] = (byte) b;
        }

        void copy(int distance, int count) {
            for (int i = 0; i < count; i++) {
                ensure();
                data[len] = data[len - distance];
                len++;
            }
        }

        byte[] toByteArray() {
            byte[] trimmed = new byte[len];
            for (int i = 0; i < len; i++) {
                trimmed[i] = data[i];
            }
            return trimmed;
        }
    }

    private static byte[] inflateZlib(byte[] data, int length) {
        if (data == null || length < 2) {
            throw new IllegalArgumentException("bad zlib");
        }
        int start = 2;
        if ((data[1] & 0x20) != 0) {
            start += 4;
        }
        OutBuffer out = new OutBuffer(Math.max(64, length * 2));
        BitReader br = new BitReader(data, start, length - start);
        boolean finalBlock = false;
        while (!finalBlock) {
            finalBlock = br.readBits(1) != 0;
            int type = br.readBits(2);
            if (type == 0) {
                br.alignToByte();
                int len = br.readByte() | (br.readByte() << 8);
                br.readByte();
                br.readByte();
                for (int i = 0; i < len; i++) {
                    out.write(br.readByte());
                }
            } else if (type == 1) {
                int[] litLen = new int[288];
                for (int i = 0; i < 144; i++) litLen[i] = 8;
                for (int i = 144; i < 256; i++) litLen[i] = 9;
                for (int i = 256; i < 280; i++) litLen[i] = 7;
                for (int i = 280; i < 288; i++) litLen[i] = 8;
                int[] distLen = new int[32];
                for (int i = 0; i < 32; i++) distLen[i] = 5;
                Huffman lit = new Huffman(litLen, 288);
                Huffman dist = new Huffman(distLen, 32);
                inflateBlock(br, lit, dist, out);
            } else if (type == 2) {
                int hlit = br.readBits(5) + 257;
                int hdist = br.readBits(5) + 1;
                int hclen = br.readBits(4) + 4;
                int[] codeLens = new int[19];
                for (int i = 0; i < hclen; i++) {
                    codeLens[INFLATE_ORDER[i] & 0xFF] = br.readBits(3);
                }
                Huffman codeHuff = new Huffman(codeLens, 19);
                int total = hlit + hdist;
                int[] lengths = new int[total];
                int idx = 0;
                while (idx < total) {
                    int sym = codeHuff.decode(br);
                    if (sym < 0) {
                        throw new IllegalArgumentException("bad code length");
                    }
                    if (sym < 16) {
                        lengths[idx++] = sym;
                    } else if (sym == 16) {
                        int repeat = br.readBits(2) + 3;
                        int prev = idx > 0 ? lengths[idx - 1] : 0;
                        while (repeat-- > 0 && idx < total) {
                            lengths[idx++] = prev;
                        }
                    } else if (sym == 17) {
                        int repeat = br.readBits(3) + 3;
                        while (repeat-- > 0 && idx < total) {
                            lengths[idx++] = 0;
                        }
                    } else if (sym == 18) {
                        int repeat = br.readBits(7) + 11;
                        while (repeat-- > 0 && idx < total) {
                            lengths[idx++] = 0;
                        }
                    }
                }
                int[] litLen = new int[hlit];
                for (int i = 0; i < hlit; i++) {
                    litLen[i] = lengths[i];
                }
                int[] distLen = new int[hdist];
                for (int i = 0; i < hdist; i++) {
                    distLen[i] = lengths[hlit + i];
                }
                Huffman lit = new Huffman(litLen, hlit);
                Huffman dist = new Huffman(distLen, hdist);
                inflateBlock(br, lit, dist, out);
            } else {
                throw new IllegalArgumentException("bad block type");
            }
        }
        return out.toByteArray();
    }

    private static void inflateBlock(BitReader br, Huffman lit, Huffman dist, OutBuffer out) {
        while (true) {
            int sym = lit.decode(br);
            if (sym < 0) {
                throw new IllegalArgumentException("bad literal");
            }
            if (sym < 256) {
                out.write(sym);
            } else if (sym == 256) {
                break;
            } else {
                int lenIdx = sym - 257;
                if (lenIdx < 0 || lenIdx >= LENGTH_BASE.length) {
                    throw new IllegalArgumentException("bad length");
                }
                int len = LENGTH_BASE[lenIdx] + br.readBits(LENGTH_EXTRA[lenIdx]);
                int distSym = dist.decode(br);
                if (distSym < 0 || distSym >= DIST_BASE.length) {
                    throw new IllegalArgumentException("bad distance");
                }
                int distance = DIST_BASE[distSym] + br.readBits(DIST_EXTRA[distSym]);
                if (distance <= 0 || distance > out.len) {
                    throw new IllegalArgumentException("bad backref");
                }
                out.copy(distance, len);
            }
        }
    }

    public static class Options {
        public boolean inJustDecodeBounds;
        public int inSampleSize;
        public Bitmap.Config inPreferredConfig = Bitmap.Config.ARGB_8888;
        public Bitmap inBitmap;
        public boolean inMutable;
        public boolean inScaled = true;
        public int inDensity;
        public int inTargetDensity;
        public int inScreenDensity;
        public int outWidth;
        public int outHeight;
        public String outMimeType;
        public byte[] inTempStorage;
        public boolean inPreferQualityOverSpeed;
        public boolean inPreferHardware;
        public int outConfig = 0;

        public Options() {}

        public void requestCancelDecode() {}
    }
}
