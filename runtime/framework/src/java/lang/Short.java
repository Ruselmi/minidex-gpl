package java.lang;

public final class Short extends Number implements Comparable<Short> {
    public static final short MIN_VALUE = -32768;
    public static final short MAX_VALUE = 32767;
    public static final int SIZE = 16;

    private final short value;

    public Short(short value) {
        this.value = value;
    }

    public static Short valueOf(short s) {
        return new Short(s);
    }

    public static short parseShort(String s) {
        return parseShort(s, 10);
    }

    public static short parseShort(String s, int radix) {
        return (short) Integer.parseInt(s, radix);
    }

    public static Short decode(String s) {
        return valueOf(parseShort(s));
    }

    public short shortValue() {
        return value;
    }

    public byte byteValue() {
        return (byte) value;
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
        return o instanceof Short && ((Short) o).value == value;
    }

    public int compareTo(Short o) {
        return value - o.value;
    }

    public static int compare(short a, short b) {
        return a - b;
    }

    public String toString() {
        return String.valueOf((int) value);
    }

    public static String toString(short s) {
        return String.valueOf((int) s);
    }
}
