package java.math;

public class BigInteger extends Number implements Comparable<BigInteger> {
    private final long value;

    public BigInteger(String val) {
        this.value = Long.parseLong(val);
    }

    public BigInteger(int signum, byte[] magnitude) {
        long v = 0L;
        for (int i = 0; i < magnitude.length; i++) {
            v = (v << 8) | (magnitude[i] & 0xffL);
        }
        this.value = signum < 0 ? -v : v;
    }

    private BigInteger(long value) {
        this.value = value;
    }

    public static BigInteger valueOf(long val) {
        return new BigInteger(val);
    }

    public BigInteger add(BigInteger val) {
        return new BigInteger(value + val.value);
    }

    public BigInteger subtract(BigInteger val) {
        return new BigInteger(value - val.value);
    }

    public BigInteger multiply(BigInteger val) {
        return new BigInteger(value * val.value);
    }

    public int compareTo(BigInteger val) {
        return value < val.value ? -1 : (value > val.value ? 1 : 0);
    }

    public int intValue() {
        return (int) value;
    }

    public long longValue() {
        return value;
    }

    public float floatValue() {
        return (float) value;
    }

    public double doubleValue() {
        return (double) value;
    }

    public byte[] toByteArray() {
        long v = value;
        int len = 1;
        while (len < 8 && (v < 0 ? -1L : 0L) != (v >> (8 * len - 1))) {
            len++;
        }
        byte[] out = new byte[len];
        for (int i = 0; i < len; i++) {
            out[len - 1 - i] = (byte) (v >> (8 * i));
        }
        return out;
    }

    public String toString() {
        return String.valueOf(value);
    }

    public String toString(int radix) {
        if (radix == 16) {
            return Long.toHexString(value);
        }
        if (radix == 2) {
            return Long.toBinaryString(value);
        }
        return String.valueOf(value);
    }

    public boolean equals(Object o) {
        return o instanceof BigInteger && ((BigInteger) o).value == value;
    }

    public int hashCode() {
        return (int) (value ^ (value >>> 32));
    }
}
