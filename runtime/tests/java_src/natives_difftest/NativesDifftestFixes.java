import java.util.Arrays;

public class NativesDifftestFixes {
    static class Nested {}
    class Inner {}

    public static void main(String[] args) {
        System.out.println(new Nested().getClass().getSimpleName());
        System.out.println(new NativesDifftestFixes().new Inner().getClass().getSimpleName());
        Object anon = new Object() {};
        System.out.println(anon.getClass().getSimpleName());
        class Local {}
        System.out.println(new Local().getClass().getSimpleName());
        System.out.println(new int[0].getClass().getSimpleName());
        System.out.println(new String[0].getClass().getSimpleName());
        System.out.println(new Nested[0].getClass().getSimpleName());
        System.out.println(String.class.getSimpleName());
        System.out.println(Integer.class.getSimpleName());

        char[] cs = {'d', 'e', 'x'};
        System.out.println(new String(cs));
        System.out.println(new String(cs, 1, 2));
        System.out.println(new String(cs, 0, 0).length());
        try {
            new String(cs, 2, 5);
        } catch (Throwable t) {
            System.out.println(t.getClass().getSimpleName());
        }
        try {
            new String((char[]) null);
        } catch (Throwable t) {
            System.out.println(t.getClass().getSimpleName());
        }

        System.out.println(String.valueOf(1.0e7));
        System.out.println(String.valueOf(0.0001));
        System.out.println(String.valueOf(1.23456789012345E20));
        System.out.println(String.valueOf(1.0E-3));
        System.out.println(String.valueOf(-0.0));
        System.out.println(String.valueOf(123.45));
        System.out.println(String.valueOf(1.0 / 3.0));
        System.out.println(String.valueOf(1.0e7f));
        System.out.println(String.valueOf(0.0001f));
        System.out.println(String.valueOf(1.2345678f));
        System.out.println(String.valueOf(0.0f));
        System.out.println(String.valueOf(-0.0f));
        System.out.println(Double.toString(1.0e7));
        System.out.println(Float.toString(1.0e-4f));

        double nan = 0.0 / 0.0;
        double inf = 1.0 / 0.0;
        System.out.println(Double.isNaN(nan));
        System.out.println(Double.isNaN(1.0));
        System.out.println(Double.isInfinite(inf));
        System.out.println(Double.isInfinite(-inf));
        System.out.println(Double.isInfinite(0.0));
        System.out.println(Float.isNaN(0.0f / 0.0f));
        System.out.println(Float.isNaN(2.0f));
        System.out.println(Float.isInfinite(1.0f / 0.0f));
        System.out.println(Float.isInfinite(1.0f));

        System.out.println(Double.compare(1.0, 2.0));
        System.out.println(Double.compare(2.0, 2.0));
        System.out.println(Double.compare(3.0, 2.0));
        System.out.println(Double.compare(0.0, -0.0));
        System.out.println(Double.compare(-0.0, 0.0));
        System.out.println(Double.compare(Double.NaN, Double.NaN));
        System.out.println(Double.compare(Double.NaN, 1.0));
        System.out.println(Double.compare(1.0, Double.NaN));
        System.out.println(Float.compare(1.0f, 2.0f));
        System.out.println(Float.compare(0.0f, -0.0f));
        System.out.println(Float.compare(Float.NaN, 1.0f));

        System.out.println(Double.parseDouble("3.14"));
        System.out.println(Double.parseDouble(" -2.5e2 "));
        System.out.println(Double.isNaN(Double.parseDouble(" NaN ")));
        System.out.println(Double.isInfinite(Double.parseDouble("Infinity")));
        System.out.println(Double.parseDouble("-Infinity"));
        System.out.println(Double.parseDouble("1.5d"));
        System.out.println(Double.parseDouble("0x1.8p3"));
        System.out.println(Double.parseDouble(".5"));
        System.out.println(Double.parseDouble("5."));
        for (String bad : new String[] {"abc", "", "1x", "Infinityx", "1e", "--1"}) {
            try {
                Double.parseDouble(bad);
                System.out.println("accepted");
            } catch (NumberFormatException e) {
                System.out.println("nfe");
            }
        }
        try {
            Double.parseDouble(null);
        } catch (Throwable t) {
            System.out.println(t.getClass().getSimpleName());
        }
        System.out.println(Float.parseFloat("1.5f"));
        System.out.println(Float.parseFloat("2.5e2"));
        System.out.println(Float.parseFloat("0x1.8p3"));
        System.out.println(Float.isNaN(Float.parseFloat("NaN")));
        try {
            Float.parseFloat("abc");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }
        try {
            Float.parseFloat(null);
        } catch (Throwable t) {
            System.out.println(t.getClass().getSimpleName());
        }

        System.out.println(Double.doubleToLongBits(Double.NaN));
        System.out.println(Double.doubleToRawLongBits(1.0));
        System.out.println(Double.longBitsToDouble(0x400921FB54442D18L));
        System.out.println(Float.floatToIntBits(Float.NaN));
        System.out.println(Float.floatToRawIntBits(1.0f));
        System.out.println(Float.intBitsToFloat(0x3f800000));

        StringBuilder sb = new StringBuilder("hello world");
        System.out.println(sb.indexOf("o"));
        System.out.println(sb.indexOf("o", 5));
        System.out.println(sb.indexOf("zz"));
        System.out.println(sb.indexOf(""));
        System.out.println(sb.indexOf("", 20));
        sb.setLength(5);
        System.out.println(sb.toString().replace((char) 0, (char) 95));
        sb.setLength(8);
        System.out.println(sb.length());
        System.out.println((int) sb.charAt(5));
        System.out.println(sb.toString().replace((char) 0, (char) 95));
        try {
            new StringBuilder("ab").setLength(-1);
        } catch (Throwable t) {
            System.out.println(t.getClass().getSimpleName());
        }
        try {
            sb.indexOf(null);
        } catch (Throwable t) {
            System.out.println(t.getClass().getSimpleName());
        }

        System.out.println(Arrays.deepToString(new int[][] {{1, 2}, {3, 4}}));
        System.out.println(Arrays.deepToString(new Object[] {new int[] {1, 2}, "x", null, new Object[] {new int[] {3}}}));
        Object[] cyc = new Object[1];
        cyc[0] = cyc;
        System.out.println(Arrays.deepToString(cyc));
        Object[] a = new Object[2];
        Object[] b = new Object[] {a};
        a[0] = b;
        a[1] = 1;
        System.out.println(Arrays.deepToString(a));
        System.out.println(Arrays.deepToString(null));

        System.out.println(String.valueOf(Math.IEEEremainder(5.0, 3.0)));
        System.out.println(String.valueOf(Math.IEEEremainder(7.0, 2.0)));
        System.out.println(String.valueOf(Math.IEEEremainder(-7.0, 2.0)));
        System.out.println(String.valueOf(Math.IEEEremainder(5.3, 2.0)));
        System.out.println(String.valueOf(Math.IEEEremainder(1.0, Double.POSITIVE_INFINITY)));
        System.out.println(Double.isNaN(Math.IEEEremainder(1.0, 0.0)));
    }
}
