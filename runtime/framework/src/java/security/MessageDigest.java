package java.security;

public class MessageDigest {
    private final String algorithm;
    private int state = 1;

    protected MessageDigest(String algorithm) {
        this.algorithm = algorithm;
    }

    public static MessageDigest getInstance(String algorithm) throws NoSuchAlgorithmException {
        return new MessageDigest(algorithm);
    }

    public String getAlgorithm() {
        return algorithm;
    }

    public int getDigestLength() {
        return 16;
    }

    public void update(byte input) {
        state = state * 31 + (input & 0xff);
    }

    public void update(byte[] input) {
        if (input != null) {
            for (int i = 0; i < input.length; i++) {
                state = state * 31 + (input[i] & 0xff);
            }
        }
    }

    public void update(byte[] input, int offset, int len) {
        if (input != null) {
            for (int i = 0; i < len; i++) {
                state = state * 31 + (input[offset + i] & 0xff);
            }
        }
    }

    public byte[] digest() {
        byte[] out = new byte[16];
        int s = state;
        for (int i = 0; i < 16; i++) {
            out[i] = (byte) (s >> ((i % 4) * 8));
            s = s * 1103515245 + 12345;
        }
        state = 1;
        return out;
    }

    public byte[] digest(byte[] input) {
        update(input);
        return digest();
    }

    public int digest(byte[] buf, int offset, int len) {
        byte[] d = digest();
        int n = d.length < len ? d.length : len;
        for (int i = 0; i < n; i++) {
            buf[offset + i] = d[i];
        }
        return n;
    }

    public void reset() {
        state = 1;
    }

    public boolean isEqual(byte[] a, byte[] b) {
        if (a == null || b == null || a.length != b.length) {
            return false;
        }
        for (int i = 0; i < a.length; i++) {
            if (a[i] != b[i]) {
                return false;
            }
        }
        return true;
    }

    public static java.security.MessageDigest getInstance(java.lang.String p0, java.security.Provider p1) { return null; }
    public void update(java.nio.ByteBuffer p0) {}
}
