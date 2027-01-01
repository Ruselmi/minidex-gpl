import java.math.BigDecimal;
import java.math.BigInteger;
import java.math.RoundingMode;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.Map;

public class FrameworkExpand12 {
    public static void main(String[] args) {
        LinkedHashMap<String, Integer> lm = new LinkedHashMap<String, Integer>();
        lm.put("b", 2);
        lm.put("a", 1);
        lm.put("c", 3);
        String order = "";
        for (String k : lm.keySet()) {
            order += k;
        }
        System.out.println(order);
        lm.put("b", 20);
        System.out.println(lm.keySet().toString());
        System.out.println(lm.values().toString());
        System.out.println(lm.entrySet().toString());
        System.out.println(lm.size() + ":" + lm.get("a") + ":" + lm.containsKey("c"));
        lm.remove("a");
        lm.put("a", 9);
        System.out.println(lm.keySet().toString());
        System.out.println(lm.remove("zzz") == null);

        LinkedHashMap<String, Integer> access = new LinkedHashMap<String, Integer>(16, 0.75f, true);
        access.put("x", 1);
        access.put("y", 2);
        access.put("z", 3);
        access.get("x");
        System.out.println(access.keySet().toString());

        LinkedHashSet<String> set = new LinkedHashSet<String>();
        set.add("c");
        set.add("a");
        set.add("b");
        set.add("a");
        System.out.println(set.toString());
        System.out.println(set.size() + ":" + set.contains("a"));
        set.remove("a");
        System.out.println(set.toString());
        System.out.println(set.toArray().length);

        System.out.println(Arrays.deepToString(new int[][] {{1, 2}, {3, 4}}));
        System.out.println(Arrays.deepToString(new Object[] {"x", null, new int[] {7}}));

        System.out.println(Byte.valueOf((byte) 5).byteValue());
        System.out.println(Byte.parseByte("-12"));
        System.out.println(Byte.toString((byte) 127));
        System.out.println(Short.valueOf((short) 300).shortValue());
        System.out.println(Short.parseShort("12"));
        System.out.println(Byte.valueOf((byte) 5).equals(Byte.valueOf((byte) 5)));

        BigDecimal a = new BigDecimal("1.50");
        BigDecimal b = new BigDecimal("2.5");
        System.out.println(a.add(b).toPlainString());
        System.out.println(a.subtract(b).toPlainString());
        System.out.println(a.multiply(b).toPlainString());
        System.out.println(a.compareTo(new BigDecimal("1.5")));
        System.out.println(a.scale() + ":" + a.precision());
        System.out.println(a.stripTrailingZeros().toString());
        System.out.println(BigDecimal.valueOf(1.5).toPlainString());
        System.out.println(new BigDecimal(7).toString());
        System.out.println(new BigDecimal(123456789012L).scale());
        System.out.println(BigInteger.valueOf(12).add(BigInteger.valueOf(30)).toString());
        System.out.println(BigInteger.valueOf(258).toByteArray().length);
        System.out.println(BigInteger.valueOf(258).toByteArray()[0] + "," + BigInteger.valueOf(258).toByteArray()[1]);
        System.out.println(RoundingMode.values().length);
        System.out.println(RoundingMode.values()[4].name());
        System.out.println(RoundingMode.valueOf(3).ordinal());

        StringBuffer sb = new StringBuffer();
        sb.append("a").append(1).append('b');
        System.out.println(sb.toString());
        sb.insert(1, "X");
        sb.delete(1, 2);
        sb.reverse();
        System.out.println(sb.toString());
        System.out.println(new StringBuffer("hello").length());
        System.out.println(new StringBuffer("iceman").reverse().toString());

        ThreadLocal<String> tl = new ThreadLocal<String>();
        System.out.println(tl.get() == null);
        tl.set("v");
        System.out.println(tl.get());
        tl.remove();
        System.out.println(tl.get() == null);

        System.out.println(new NullPointerException("npe").getMessage());
        System.out.println(new UnsupportedOperationException("uoe").getMessage());
        System.out.println(new IndexOutOfBoundsException("ioobe").getMessage());
        System.out.println(new ArithmeticException("ae").getMessage());
        System.out.println(new SecurityException("se").getMessage());
        System.out.println(new AssertionError("as").getMessage());
        try {
            throw new NullPointerException("thrown");
        } catch (RuntimeException e) {
            System.out.println("caught:" + e.getMessage());
        }
        try {
            throw new AssertionError("err");
        } catch (Error e) {
            System.out.println("error:" + e.getMessage());
        }
    }
}
