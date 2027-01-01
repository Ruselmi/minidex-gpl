package java.math;

public class BigDecimal extends Number implements Comparable<BigDecimal> {
    private final long unscaled;
    private final int scale;

    public BigDecimal(String val) {
        String s = val == null ? "0" : val.trim();
        int exp = 0;
        int ei = s.indexOf('E');
        if (ei < 0) {
            ei = s.indexOf('e');
        }
        if (ei >= 0) {
            exp = Integer.parseInt(s.substring(ei + 1));
            s = s.substring(0, ei);
        }
        int dot = s.indexOf('.');
        int sc = 0;
        if (dot >= 0) {
            sc = s.length() - dot - 1;
            s = s.substring(0, dot) + s.substring(dot + 1);
        }
        int begin = 0;
        if (s.length() > 0 && (s.charAt(0) == '+' || s.charAt(0) == '-')) {
            begin = 1;
        }
        if (begin > 0) {
            s = s.substring(0, begin) + s.substring(begin).replace("+", "");
            s = s.replace(" ", "");
        }
        long u = 0L;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < '0' || c > '9') {
                continue;
            }
            u = u * 10L + (c - '0');
        }
        sc -= exp;
        if (sc < 0) {
            for (int i = 0; i < -sc; i++) {
                u = u * 10L;
            }
            sc = 0;
        }
        this.unscaled = u;
        this.scale = sc;
    }

    private BigDecimal(long unscaled, int scale) {
        this.unscaled = unscaled;
        this.scale = scale;
    }

    public BigDecimal(int val) {
        this((long) val, 0);
    }

    public BigDecimal(long val) {
        this(val, 0);
    }

    public BigDecimal(double val) {
        this(String.valueOf(val));
    }

    public static BigDecimal valueOf(double val) {
        return new BigDecimal(String.valueOf(val));
    }

    public static BigDecimal valueOf(long val) {
        return new BigDecimal(val, 0);
    }

    public static BigDecimal valueOf(long unscaledVal, int scale) {
        return new BigDecimal(unscaledVal, scale);
    }

    private static long pow10(int n) {
        long r = 1L;
        for (int i = 0; i < n; i++) {
            r *= 10L;
        }
        return r;
    }

    private static long abs(long v) {
        return v < 0 ? -v : v;
    }

    private static BigDecimal align(BigDecimal a, BigDecimal b, int scale, long[] out) {
        out[0] = a.unscaled * pow10(scale - a.scale);
        out[1] = b.unscaled * pow10(scale - b.scale);
        return new BigDecimal(0L, scale);
    }

    public BigDecimal add(BigDecimal augend) {
        int sc = scale > augend.scale ? scale : augend.scale;
        long[] p = new long[2];
        align(this, augend, sc, p);
        return new BigDecimal(p[0] + p[1], sc);
    }

    public BigDecimal subtract(BigDecimal subtrahend) {
        int sc = scale > subtrahend.scale ? scale : subtrahend.scale;
        long[] p = new long[2];
        align(this, subtrahend, sc, p);
        return new BigDecimal(p[0] - p[1], sc);
    }

    public BigDecimal multiply(BigDecimal multiplicand) {
        return new BigDecimal(unscaled * multiplicand.unscaled, scale + multiplicand.scale);
    }

    public int compareTo(BigDecimal val) {
        int sc = scale > val.scale ? scale : val.scale;
        long[] p = new long[2];
        align(this, val, sc, p);
        if (p[0] < p[1]) {
            return -1;
        }
        if (p[0] > p[1]) {
            return 1;
        }
        return 0;
    }

    public int scale() {
        return scale;
    }

    public int precision() {
        long v = abs(unscaled);
        int digits = 1;
        while (v >= 10L) {
            v /= 10L;
            digits++;
        }
        return digits;
    }

    public BigDecimal stripTrailingZeros() {
        long u = unscaled;
        int sc = scale;
        while (sc > 0 && u % 10L == 0L) {
            u /= 10L;
            sc--;
        }
        return new BigDecimal(u, sc);
    }

    public String toPlainString() {
        String digits = String.valueOf(abs(unscaled));
        if (scale == 0) {
            return (unscaled < 0 ? "-" : "") + digits;
        }
        while (digits.length() <= scale) {
            digits = "0" + digits;
        }
        int split = digits.length() - scale;
        String out = digits.substring(0, split) + "." + digits.substring(split);
        return (unscaled < 0 ? "-" : "") + out;
    }

    public String toString() {
        return toPlainString();
    }

    public int intValue() {
        return (int) (unscaled / pow10(scale));
    }

    public long longValue() {
        return unscaled / pow10(scale);
    }

    public float floatValue() {
        return (float) doubleValue();
    }

    public double doubleValue() {
        return (double) unscaled / (double) pow10(scale);
    }

    public boolean equals(Object o) {
        if (!(o instanceof BigDecimal)) {
            return false;
        }
        BigDecimal b = (BigDecimal) o;
        return compareTo(b) == 0 && scale == b.scale;
    }

    public int hashCode() {
        return (int) (unscaled * 31 + scale);
    }
}
