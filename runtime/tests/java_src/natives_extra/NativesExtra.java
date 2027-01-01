import java.util.Locale;

public class NativesExtra {
    public static void main(String[] args) {
        System.out.println(String.format("%s=%d", "x", 42));
        System.out.println(String.format("[%5d] [%-5d] [%05d] [%05d]", 42, 42, 42, -42));
        System.out.println(String.format("%.2f %f %s", 3.14159, 2.0, null));
        System.out.println(String.format("%d%%", 75));
        System.out.println(String.format("%x %X %o %c %b", 255, 255, 8, 'A', true));
        System.out.println(String.format("%s %s", 12, 3.5f));
        System.out.println(String.format(Locale.ROOT, "%s-%03d", "id", 7));
        System.out.printf("%s=%05d%n", "n", 9);
        System.out.printf(Locale.US, "%.1f%n", 2.34);
        System.out.println(Integer.toBinaryString(10));
        System.out.println(Integer.toBinaryString(-1));
        System.out.println(Integer.toOctalString(-1));
        System.out.println(Integer.toHexString(-1));
        System.out.println(Integer.toString(255, 16));
        System.out.println(Integer.toString(-42, 2));
        System.out.println(Integer.toString(100, 40));
        System.out.println(Integer.max(3, 9));
        System.out.println(Integer.min(3, 9));
        System.out.println(Integer.compare(3, 9));
        System.out.println(Integer.compare(9, 9));
        System.out.println(Integer.compare(9, 3));
        System.out.println(Integer.bitCount(255));
        System.out.println(Integer.bitCount(-1));
        System.out.println(Integer.decode("0x1F").intValue());
        System.out.println(Integer.decode("#2A").intValue());
        System.out.println(Integer.decode("-010").intValue());
        System.out.println(Integer.decode("123").intValue());
        try {
            Integer.decode("0xZZ");
            System.out.println("bad");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }
        System.out.println(Boolean.parseBoolean("true"));
        System.out.println(Boolean.parseBoolean("TRUE"));
        System.out.println(Boolean.parseBoolean("yes"));
        System.out.println(Boolean.toString(false));
        System.out.println(Boolean.valueOf("TrUe").booleanValue());
        System.out.println(Boolean.valueOf("false").booleanValue());
        System.out.println(Boolean.toString(Boolean.valueOf(true).booleanValue()));
        System.out.println(Character.toUpperCase('a'));
        System.out.println(Character.toLowerCase('A'));
        System.out.println(Character.toString('Z'));
        System.out.println(Character.toUpperCase('5'));
        System.out.println(Math.round(2.5));
        System.out.println(Math.round(-2.5));
        System.out.println(Math.round(3.49f));
        System.out.println(Math.round(3.5f));
        System.out.println(Math.floor(-1.5));
        System.out.println(Math.ceil(1.2));
        System.out.println(Math.atan2(1.0, 1.0));
        System.out.println(Math.pow(2.0, 10.0));
    }
}
