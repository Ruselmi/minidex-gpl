package android.util;

public class Base64 {
    public static final int DEFAULT = 0;
    public static final int NO_PADDING = 1;
    public static final int NO_WRAP = 2;
    public static final int CRLF = 4;
    public static final int URL_SAFE = 8;
    public static final int NO_CLOSE = 16;

    private static final char[] ALPHABET =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/".toCharArray();
    private static final char[] URL_ALPHABET =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_".toCharArray();

    private Base64() {}

    public static String encodeToString(byte[] input, int flags) {
        byte[] encoded = encode(input, flags);
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < encoded.length; i++) {
            sb.append((char) (encoded[i] & 0xff));
        }
        return sb.toString();
    }

    public static String encodeToString(byte[] input, int offset, int len, int flags) {
        byte[] slice = new byte[len];
        for (int i = 0; i < len; i++) {
            slice[i] = input[offset + i];
        }
        return encodeToString(slice, flags);
    }

    public static byte[] encode(byte[] input, int flags) {
        boolean urlSafe = (flags & URL_SAFE) != 0;
        boolean wrap = (flags & NO_WRAP) == 0;
        char[] table = urlSafe ? URL_ALPHABET : ALPHABET;
        StringBuilder sb = new StringBuilder();
        int i = 0;
        while (i + 2 < input.length) {
            int v = ((input[i] & 0xff) << 16) | ((input[i + 1] & 0xff) << 8) | (input[i + 2] & 0xff);
            sb.append(table[(v >> 18) & 0x3f]);
            sb.append(table[(v >> 12) & 0x3f]);
            sb.append(table[(v >> 6) & 0x3f]);
            sb.append(table[v & 0x3f]);
            i += 3;
            if (wrap && sb.length() % 76 == 0) {
                sb.append('\n');
            }
        }
        if (i < input.length) {
            int v = (input[i] & 0xff) << 16;
            if (i + 1 < input.length) {
                v |= (input[i + 1] & 0xff) << 8;
            }
            sb.append(table[(v >> 18) & 0x3f]);
            sb.append(table[(v >> 12) & 0x3f]);
            if (i + 1 < input.length) {
                sb.append(table[(v >> 6) & 0x3f]);
            } else if ((flags & NO_PADDING) == 0) {
                sb.append('=');
            }
            if ((flags & NO_PADDING) == 0) {
                sb.append('=');
            }
        }
        return sb.toString().getBytes();
    }

    public static byte[] decode(String str, int flags) {
        return decode(str.getBytes(), flags);
    }

    public static byte[] decode(byte[] input, int flags) {
        int[] map = new int[256];
        for (int i = 0; i < 256; i++) {
            map[i] = -1;
        }
        for (int i = 0; i < 64; i++) {
            map[ALPHABET[i]] = i;
            map[URL_ALPHABET[i]] = i;
        }
        java.util.ArrayList<Integer> out = new java.util.ArrayList<Integer>();
        int buf = 0;
        int bits = 0;
        for (int i = 0; i < input.length; i++) {
            int c = input[i] & 0xff;
            int v = map[c];
            if (v < 0) {
                continue;
            }
            buf = (buf << 6) | v;
            bits += 6;
            if (bits >= 8) {
                bits -= 8;
                out.add(Integer.valueOf((buf >> bits) & 0xff));
            }
        }
        byte[] result = new byte[out.size()];
        for (int i = 0; i < result.length; i++) {
            result[i] = (byte) out.get(i).intValue();
        }
        return result;
    }
}
