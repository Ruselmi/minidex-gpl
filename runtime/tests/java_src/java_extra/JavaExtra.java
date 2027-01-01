public class JavaExtra {
    public static void main(String[] args) {
        System.out.println(Integer.parseInt("42"));
        System.out.println(Integer.parseInt("-2147483648"));
        System.out.println(Integer.parseInt("7fffffff", 16));
        System.out.println(Integer.parseInt("101", 2));
        System.out.println(Integer.parseInt("+7"));
        try {
            Integer.parseInt("abc");
            System.out.println("bad");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }
        try {
            Integer.parseInt("99999999999999999999");
            System.out.println("bad");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }
        try {
            Integer.parseInt("10", 1);
            System.out.println("bad");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }
        System.out.println(Integer.toString(-42));
        System.out.println(Integer.toHexString(-1));
        System.out.println(Integer.toHexString(255));
        System.out.println(Integer.valueOf(7).intValue());
        System.out.println(Long.parseLong("1234567890123"));
        System.out.println(Long.parseLong("-9223372036854775808"));
        System.out.println(Long.toString(Long.parseLong("9000000000")));
        System.out.println(Long.valueOf(Long.parseLong("123456789012")).longValue());
        try {
            Long.parseLong("x1");
            System.out.println("bad");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }
        System.out.println(Math.abs(-5));
        System.out.println(Math.abs(Long.parseLong("-5000000000")));
        System.out.println(Math.min(3, 9));
        System.out.println(Math.max(3, 9));
        System.out.println(Math.min(Long.parseLong("10"), Long.parseLong("4")));
        System.out.println(Math.max(Long.parseLong("10"), Long.parseLong("4")));
        System.out.println(Math.sqrt(16.0) == 4.0);
        System.out.println(System.nanoTime() >= 0);
        System.out.println(System.currentTimeMillis() >= 0);
        System.out.println(Character.isDigit('7'));
        System.out.println(Character.isDigit('a'));
        System.out.println(Character.isLetter('a'));
        System.out.println(Character.isLetter('1'));
        System.out.println(Character.digit('7', 10));
        System.out.println(Character.digit('f', 16));
        System.out.println(Character.digit('g', 16));
        System.out.println(String.valueOf(true));
        System.out.println(String.valueOf(false));
        System.out.println(String.valueOf(1.5f));
        System.out.println(String.valueOf(2.0));
        System.out.println(String.valueOf(Math.sqrt(2.0)));
        System.out.println(String.valueOf('Z'));
        System.out.println("  hi \t\n".trim());
        System.out.println("AbC".toUpperCase());
        System.out.println("AbC".toLowerCase());
        System.out.println("banana".replace('a', 'x'));
        System.out.println("hello".endsWith("lo"));
        System.out.println("hello".endsWith("x"));
        System.out.println("hello world hello".lastIndexOf('o'));
        System.out.println("hello world hello".lastIndexOf('z'));
        System.out.println("hello world".indexOf('w'));
        System.out.println("hello".indexOf('z'));
        StringBuilder sb = new StringBuilder("abc");
        System.out.println(sb.reverse().toString());
        sb = new StringBuilder("abc");
        System.out.println(sb.insert(1, "XY").toString());
        sb = new StringBuilder("abc");
        System.out.println(sb.charAt(1));
        sb = new StringBuilder("abc");
        System.out.println(sb.deleteCharAt(1).toString());
        try {
            new StringBuilder("abc").charAt(5);
            System.out.println("bad");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("abc").insert(9, "x");
            System.out.println("bad");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("abc").deleteCharAt(-1);
            System.out.println("bad");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
    }
}
