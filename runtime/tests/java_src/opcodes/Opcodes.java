public class Opcodes {
    static final int[] BIG_I = {1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16};
    static final long[] BIG_J = {1L, 2L, 3000000000L, 4L, 5L, 6L, 7L, 8L};
    static final float[] BIG_F = {1.0f, 1.5f, 2.0f, 2.5f, 3.0f, 3.5f, 4.0f, 4.5f};
    static final double[] BIG_D = {1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5};
    static final char[] BIG_C = {'h', 'e', 'l', 'l', 'o'};
    static final byte[] BIG_B = {1, -2, 3, -4, 5};
    static final short[] BIG_S = {1, -2, 300};

    public static void main(String[] args) {
        floatMath(5.5f, 2.0f, 7.5, 2.0);
        conversions(-1234567, 1234567890123L, 12.75f, -42.5);
        longMath(0x123456789L, 0x0F0F0F0FL);
        comparisons(5L, -3L, 1.5f, 2.5f, 4.0, 4.0);
        comparisons(-7L, -7L, 0.0f / 0.0f, 1.0f, 1.0, 0.0 / 0.0);
        switches(12, 50);
        arrays();
    }

    static void floatMath(float a, float b, double da, double db) {
        System.out.println((int) (a + b));
        System.out.println((int) (a - b));
        System.out.println((int) (a * b));
        System.out.println((int) (a / b));
        System.out.println(a % b);
        System.out.println(-a);
        float neg = -a;
        System.out.println(neg);
        System.out.println(da + db);
        System.out.println(da - db);
        System.out.println(da * db);
        System.out.println(da / db);
        System.out.println(da % db);
        System.out.println(-da);
    }

    static void conversions(int i, long l, float f, double d) {
        System.out.println((int) (byte) i);
        System.out.println((int) (char) i);
        System.out.println((int) (short) i);
        System.out.println(i);
        float fi = i;
        System.out.println((int) fi);
        double di = i;
        System.out.println((long) di);
        float lf = l;
        System.out.println((long) lf);
        double ld = l;
        System.out.println((long) ld);
        System.out.println((int) l);
        System.out.println((int) f);
        System.out.println((long) f);
        System.out.println((int) (-f));
        double fd = f;
        System.out.println((long) (fd * 100.0));
        System.out.println(fd);
        System.out.println((int) d);
        System.out.println((long) d);
        float df = (float) d;
        System.out.println(df);
    }

    static void longMath(long x, long y) {
        System.out.println(x + y);
        System.out.println(x - y);
        System.out.println(x * y);
        System.out.println(x / y);
        System.out.println(x % y);
        System.out.println(x & y);
        System.out.println(x | y);
        System.out.println(x ^ y);
        System.out.println(x << 5);
        System.out.println(x >> 3);
        System.out.println(x >>> 3);
        System.out.println(-x);
        System.out.println(~x);
    }

    static void comparisons(long a, long b, float fa, float fb, double da, double db) {
        System.out.println(a < b ? -1 : (a == b ? 0 : 1));
        System.out.println(a > b ? 1 : (a == b ? 0 : -1));
        System.out.println(fa < fb ? -1 : (fa == fb ? 0 : 1));
        System.out.println(fa > fb ? 1 : (fa == fb ? 0 : -1));
        System.out.println(da < db ? -1 : (da == db ? 0 : 1));
        System.out.println(da > db ? 1 : (da == db ? 0 : -1));
    }

    static int packed(int x) {
        switch (x) {
            case 10: return 100;
            case 11: return 101;
            case 12: return 102;
            case 13: return 103;
            case 14: return 104;
            default: return -1;
        }
    }

    static int sparse(int x) {
        switch (x) {
            case -1000: return 1;
            case 0: return 2;
            case 77: return 3;
            case 123456: return 4;
            case 999999: return 5;
            default: return 0;
        }
    }

    static void switches(int a, int b) {
        System.out.println(packed(a));
        System.out.println(packed(b));
        System.out.println(sparse(a));
        System.out.println(sparse(b));
    }

    static void arrays() {
        int isum = 0;
        for (int v : BIG_I) isum += v;
        System.out.println(isum);
        long lsum = 0;
        for (long v : BIG_J) lsum += v;
        System.out.println(lsum);
        float fsum = 0;
        for (float v : BIG_F) fsum += v;
        System.out.println(fsum);
        double dsum = 0;
        for (double v : BIG_D) dsum += v;
        System.out.println(dsum);
        System.out.println(BIG_C[0]);
        System.out.println(BIG_C[4]);
        System.out.println(BIG_B[1]);
        System.out.println(BIG_S[2]);
    }
}
