public class FloatCase {
    static double sum(double... xs) {
        double t = 0;
        for (double x : xs) t += x;
        return t;
    }

    public static void main(String[] args) {
        double d = 3.5;
        float f = 1.25f;
        System.out.println(d + f);
        System.out.println(d - f);
        System.out.println(d * f);
        System.out.println(d / f);
        System.out.println(d % f);
        System.out.println(1.0 / 0.0);
        System.out.println(-1.0 / 0.0);
        System.out.println(0.0 / 0.0);
        System.out.println((0.0 / 0.0) != (0.0 / 0.0));
        System.out.println(1.0 / 0.0 > 1e300);
        System.out.println(0.1 + 0.2);
        System.out.println(1.0 - 0.9);
        System.out.println((float) (0.1 + 0.2));
        System.out.println(3.7 % 1.3);
        System.out.println(-3.7 % 1.3);

        System.out.println((int) 3.99);
        System.out.println((int) -3.99);
        System.out.println((int) 1e20);
        System.out.println((long) 1e20);
        System.out.println((int) Double.NaN);
        System.out.println((long) Double.POSITIVE_INFINITY);
        System.out.println((float) 1e40);
        System.out.println((double) 1.5f);

        System.out.println(0.1 == 0.1);
        System.out.println(Double.NaN == Double.NaN);
        System.out.println(Double.NaN != Double.NaN);
        System.out.println(0.0 == -0.0);
                System.out.println(1.5 < 2.0);
        System.out.println(2.5f > 2.0f);
        
        System.out.println(Math.sqrt(2.0));
        System.out.println(Math.sqrt(-1.0));
        System.out.println(Math.floor(-1.5));
        System.out.println(Math.ceil(1.5));
        System.out.println(Math.round(2.5));
        System.out.println(Math.round(-2.5));
        System.out.println(Math.abs(-4.5));
        System.out.println(Math.max(1.5, 2.5));
        System.out.println(Math.min(-0.0, 0.0));
        System.out.println(Math.pow(2.0, 10.0));

        System.out.println(Double.toString(1.0 / 3.0));
        System.out.println("x=" + 1.5 + ",y=" + f + ",z=" + (d * 2));
        System.out.println(Double.toString(2.75));
        System.out.println(sum(0.5, 0.25, 0.125));

        double acc = 1.0;
        for (int i = 0; i < 10; i++) {
            acc = acc / 3.0 + i * 0.25;
        }
        System.out.println(acc);
        float facc = 1.0f;
        for (int i = 1; i <= 8; i++) {
            facc *= i * 0.5f;
        }
        System.out.println(facc);
        int x = 7;
        double mixed = x / 2;
        double mixed2 = x / 2.0;
        System.out.println(mixed + ":" + mixed2);
        System.out.println((5.0 * 9007199254740993L) == 45035996273704960.0);
    }
}
