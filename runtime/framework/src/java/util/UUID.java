package java.util;

public final class UUID implements Comparable<UUID> {
    private final long mostSigBits;
    private final long leastSigBits;

    public UUID(long mostSigBits, long leastSigBits) {
        this.mostSigBits = mostSigBits;
        this.leastSigBits = leastSigBits;
    }

    public static UUID randomUUID() {
        Random r = new Random();
        long msb = r.nextLong() & 0xffffffffffff0fffL | 0x0000000000004000L;
        long lsb = r.nextLong() & 0x3fffffffffffffffL | 0x8000000000000000L;
        return new UUID(msb, lsb);
    }

    public static UUID nameUUIDFromBytes(byte[] name) {
        long msb = 0;
        long lsb = 0;
        for (int i = 0; i < name.length; i++) {
            if (i < 8) {
                msb = (msb << 8) | (name[i] & 0xff);
            } else if (i < 16) {
                lsb = (lsb << 8) | (name[i] & 0xff);
            }
        }
        return new UUID(msb, lsb);
    }

    public static UUID fromString(String name) {
        String s = name.replace("-", "");
        if (s.length() != 32) {
            throw new IllegalArgumentException("Invalid UUID string: " + name);
        }
        long msb = parseHex(s, 0, 16);
        long lsb = parseHex(s, 16, 32);
        return new UUID(msb, lsb);
    }

    private static long parseHex(String s, int from, int to) {
        long v = 0;
        for (int i = from; i < to; i++) {
            int d = Character.digit(s.charAt(i), 16);
            if (d < 0) {
                throw new NumberFormatException("Invalid UUID string: " + s);
            }
            v = (v << 4) | d;
        }
        return v;
    }

    public long getMostSignificantBits() {
        return mostSigBits;
    }

    public long getLeastSignificantBits() {
        return leastSigBits;
    }

    public int version() {
        return (int) ((mostSigBits >> 12) & 0xf);
    }

    public int variant() {
        return (int) ((leastSigBits >>> 63) & 0x3);
    }

    public String toString() {
        String hex = toHex(mostSigBits) + toHex(leastSigBits);
        return hex.substring(0, 8) + "-" + hex.substring(8, 12) + "-" + hex.substring(12, 16)
                + "-" + hex.substring(16, 20) + "-" + hex.substring(20, 32);
    }

    private static String toHex(long v) {
        String s = Long.toHexString(v);
        while (s.length() < 16) {
            s = "0" + s;
        }
        return s;
    }

    public int hashCode() {
        long h = mostSigBits ^ leastSigBits;
        return (int) (h ^ (h >>> 32));
    }

    public boolean equals(Object o) {
        if (!(o instanceof UUID)) {
            return false;
        }
        UUID u = (UUID) o;
        return mostSigBits == u.mostSigBits && leastSigBits == u.leastSigBits;
    }

    public int compareTo(UUID other) {
        if (other == null) {
            throw new NullPointerException();
        }
        if (mostSigBits != other.mostSigBits) {
            return mostSigBits < other.mostSigBits ? -1 : 1;
        }
        if (leastSigBits != other.leastSigBits) {
            return leastSigBits < other.leastSigBits ? -1 : 1;
        }
        return 0;
    }
}
