package java.lang;

public final class Byte extends Number implements Comparable<Byte> {
    public static final byte MIN_VALUE = -128;
    public static final byte MAX_VALUE = 127;
    public static final int SIZE = 8;

    private final byte value;

    public Byte(byte value) {
        this.value = value;
    }

    public static Byte valueOf(byte b) {
        return new Byte(b);
    }

    public static byte parseByte(String s) {
        return parseByte(s, 10);
    }

    public static byte parseByte(String s, int radix) {
        return (byte) Integer.parseInt(s, radix);
    }

    public static Byte decode(String s) {
        return valueOf(parseByte(s));
    }

    public byte byteValue() {
        return value;
    }

    public short shortValue() {
        return value;
    }

    public int intValue() {
        return value;
    }

    public long longValue() {
        return value;
    }

    public float floatValue() {
        return value;
    }

    public double doubleValue() {
        return value;
    }

    public int hashCode() {
        return value;
    }

    public boolean equals(Object o) {
        return o instanceof Byte && ((Byte) o).value == value;
    }

    public int compareTo(Byte o) {
        return value - o.value;
    }

    public static int compare(byte a, byte b) {
        return a - b;
    }

    public String toString() {
        return String.valueOf((int) value);
    }

    public static String toString(byte b) {
        return String.valueOf((int) b);
    }
}
