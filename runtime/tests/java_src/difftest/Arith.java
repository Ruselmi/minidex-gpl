public class Arith {
    static int wrapAdd(int a, int b) {
        return a + b;
    }

    static long mix(long a, long b, int s) {
        return (a * b) + (a >> s) - (b << (s & 7)) + (~a);
    }

    public static void main(String[] args) {
        int a = 2147483647;
        System.out.println(a + 1);
        System.out.println(a * 2);
        System.out.println(-2147483648 - 1);
        System.out.println(-2147483648 / -1);
        System.out.println(-2147483648 % -1);
        System.out.println(7 / 2);
        System.out.println(-7 / 2);
        System.out.println(7 / -2);
        System.out.println(-7 / -2);
        System.out.println(7 % 3);
        System.out.println(-7 % 3);
        System.out.println(7 % -3);
        System.out.println(-7 % -3);
        System.out.println(0x7fffffff & 0xff);
        System.out.println(0x80000000 | 1);
        System.out.println(0x80000000 >> 4);
        System.out.println(0x80000000 >>> 4);
        System.out.println(-1 >>> 1);
        System.out.println(1 << 31);
        System.out.println(1 << 32);
        System.out.println(16 >> 33);
        System.out.println(0x12345678 ^ 0x0f0f0f0f);
        System.out.println(~0);
        System.out.println(Integer.MAX_VALUE);
        System.out.println(Integer.MIN_VALUE);
        System.out.println(Integer.toHexString(-1));
        System.out.println(Integer.parseInt("-42"));
        System.out.println(Long.parseLong("9000000000000"));
        System.out.println(Math.abs(-123));
        System.out.println(Math.abs(-2147483648));
        System.out.println(Math.max(3, 9));
        System.out.println(Math.min(-3, -9));

        long l = 9223372036854775807L;
        System.out.println(l + 1);
        System.out.println(l * 3);
        System.out.println(-9223372036854775808L - 1);
        System.out.println(-9223372036854775808L / -1);
        System.out.println(1234567890123L * 1000L);
        System.out.println(1234567890123L / 7L);
        System.out.println(1234567890123L % 100L);
        System.out.println(-1234567890123L / 7L);
        System.out.println(-1234567890123L % 100L);
        System.out.println(1L << 63);
        System.out.println(1L << 64);
        System.out.println(-1L >>> 1);
        System.out.println(-1L >> 1);
        System.out.println(255L & 0xfeL);
        System.out.println(0x00ff00ff00ff00ffL | 0xf000000000000000L);
        System.out.println(mix(12345L, 67890L, 3));
        System.out.println(mix(-1L, 0x7fffffffL, 31));

        int i = 5;
        i += 7;
        i *= 3;
        i -= 2;
        i /= 4;
        i %= 5;
        System.out.println(i);
        long j = 10;
        j <<= 3;
        j >>= 2;
        j |= 0x100;
        j &= 0x1ff;
        j ^= 0x55;
        System.out.println(j);

        byte b = (byte) 0xff;
        short s = (short) 0xbfef;
        char c = 'A';
        System.out.println((int) b);
        System.out.println((int) s);
        System.out.println((int) c + 1);
        System.out.println((char) (c + 2));
        System.out.println((byte) (b + 1));
        int idx = 0;
        int[] vals = {10, 20, 30};
        System.out.println(vals[idx++ + 1] += 5);
        System.out.println(vals[1] + "," + idx);

        for (int k = -2; k <= 2; k++) {
            if (k == 0) {
                System.out.println("0:skipped");
            } else {
                System.out.println(k + ":" + (100 / k) + ":" + (100 % k));
            }
        }
    }
}
