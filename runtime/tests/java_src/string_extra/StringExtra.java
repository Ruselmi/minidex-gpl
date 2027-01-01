public class StringExtra {
    public static void main(String[] args) {
        String s = "Hello, World";
        System.out.println(s.contains("World"));
        System.out.println(s.contains("world"));
        System.out.println(s.contains(""));
        System.out.println(s.contains(s));
        System.out.println("abc".replace("b", "XX"));
        System.out.println("aaa".replace("aa", "b"));
        System.out.println("abcabc".replace("ab", "z"));
        System.out.println("abc".replace("", "-"));
        System.out.println("mississippi".replace("iss", "X"));
        System.out.println("abc".compareTo("abd"));
        System.out.println("abc".compareTo("abc"));
        System.out.println("ab".compareTo("abc"));
        System.out.println("abc".compareTo("ab"));
        System.out.println("ABC".compareToIgnoreCase("abd"));
        System.out.println("abc".compareToIgnoreCase("ABC"));
        System.out.println("abc".compareToIgnoreCase("ABD"));
        System.out.println("Hello".equalsIgnoreCase("hELLO"));
        System.out.println("Hello".equalsIgnoreCase("hELLO!"));
        System.out.println("Hello".equalsIgnoreCase(null));
        System.out.println("Hello".regionMatches(0, "Hey", 0, 2));
        System.out.println("Hello".regionMatches(1, "ell", 0, 3));
        System.out.println("Hello".regionMatches(1, "ELL", 0, 3));
        System.out.println("Hello".regionMatches(true, 1, "ELL", 0, 3));
        System.out.println("Hello".regionMatches(3, "lo", 0, 2));
        System.out.println("Hello".regionMatches(4, "lo", 0, 2));
        System.out.println("Hello".regionMatches(0, "xyz", 1, 3));
        System.out.println(s.codePointAt(0));
        System.out.println(s.codePointAt(7));
        String emoji = "a\uD83D\uDE00b";
        System.out.println(emoji.length());
        System.out.println(emoji.codePointAt(0));
        System.out.println(emoji.codePointAt(1));
        System.out.println(emoji.codePointAt(3));
        System.out.println(emoji.codePointCount(0, emoji.length()));
        char[] cs = "Hi\u00e9".toCharArray();
        System.out.println(cs.length);
        System.out.println((int) cs[0]);
        System.out.println((int) cs[2]);
        byte[] bs = "Hello".getBytes();
        System.out.println(bs.length);
        for (int i = 0; i < bs.length; i++) {
            System.out.print((bs[i] & 0xFF) + " ");
        }
        System.out.println();
        try {
            byte[] bs2 = "H\u00e9llo".getBytes("UTF-8");
            System.out.println(bs2.length + " " + (bs2[1] & 0xFF));
            byte[] ascii = "abc".getBytes("US-ASCII");
            System.out.println(ascii.length + " " + (ascii[0] & 0xFF));
        } catch (Exception e) {
            System.out.println("enc");
        }
        System.out.println("Hello".startsWith("ell", 1));
        System.out.println("Hello".startsWith("Hel", 0));
        System.out.println("Hello".startsWith("Hel", 1));
        System.out.println("Hello".startsWith("", 5));
        System.out.println("Hello".startsWith("", 6));
        System.out.println("Hello".startsWith("l", -1));
        System.out.println(String.join(",", "a", "b", "c"));
        System.out.println(String.join("", "x", "y"));
        System.out.println(String.join("-", "x", null, "y"));
        System.out.println(Math.floorMod(5, 3));
        System.out.println(Math.floorMod(-5, 3));
        System.out.println(Math.floorMod(5, -3));
        System.out.println(Math.floorMod(-5, -3));
        System.out.println(Math.floorMod(6, 3));
        System.out.println(Math.floorMod(-6, 3));
        System.out.println(Math.floorMod(5L, 3L));
        System.out.println(Math.floorMod(-5L, 3L));
        System.out.println(Math.floorDiv(7, 2));
        System.out.println(Math.floorDiv(-7, 2));
        System.out.println(Math.floorDiv(7, -2));
        System.out.println(Math.floorDiv(-8, 2));
        System.out.println(Math.floorDiv(7L, 2L));
        System.out.println(Math.floorDiv(-7L, 2L));
        try {
            Math.floorMod(1, 0);
            System.out.println("no");
        } catch (ArithmeticException e) {
            System.out.println("ae");
        }
        try {
            Math.floorDiv(1, 0);
            System.out.println("no");
        } catch (ArithmeticException e) {
            System.out.println("ae");
        }
        System.out.println(Math.signum(2.5));
        System.out.println(Math.signum(-0.0));
        System.out.println(Math.signum(0.0));
        System.out.println(Math.signum(-3.0));
        System.out.println(Math.signum(Double.NaN));
        System.out.println(Math.signum(4.0f));
        System.out.println(Math.exp(0.0));
        System.out.println(Math.exp(1.0));
        System.out.println(Math.log(1.0));
        System.out.println(Math.log(Math.E));
        System.out.println(Math.log10(1000.0));
        System.out.println(Math.hypot(3.0, 4.0));
        System.out.println(Math.sin(0.0));
        System.out.println(Math.cos(0.0));
        System.out.println(Math.tan(0.0));
        System.out.println(Math.asin(0.0));
        System.out.println(Math.acos(1.0));
        System.out.println(Math.atan(1.0));
        System.out.println(Math.cbrt(27.0));
        System.out.println(Math.cbrt(-8.0));
        System.out.println(Math.toRadians(180.0));
        System.out.println(Math.toDegrees(Math.PI));
        System.out.println(Math.copySign(3.0, -1.0));
        System.out.println(Math.copySign(-3.0, 1.0));
        System.out.println(Math.copySign(2.5f, -0.0f));
        System.out.println(Math.rint(2.5));
        System.out.println(Math.rint(3.5));
        System.out.println(Math.rint(-2.5));
        System.out.println(Math.min(1.5, 2.5));
        System.out.println(Math.max(1.5, 2.5));
        System.out.println(Math.min(-0.0, 0.0));
        System.out.println(Math.max(-0.0, 0.0));
        System.out.println(Math.min(1.5f, 2.5f));
        System.out.println(Math.max(1.5f, 2.5f));
        System.out.println(Math.min(Double.NaN, 1.0));
        System.out.println(Math.max(Double.NaN, 1.0));
        double r = Math.random();
        System.out.println(r >= 0.0 && r < 1.0);
        System.out.println(Character.getNumericValue('7'));
        System.out.println(Character.getNumericValue('a'));
        System.out.println(Character.getNumericValue('Z'));
        System.out.println(Character.getNumericValue('!'));
        System.out.println(Character.isWhitespace(' '));
        System.out.println(Character.isWhitespace('\t'));
        System.out.println(Character.isWhitespace('\u00A0'));
        System.out.println(Character.isWhitespace('a'));
        System.out.println(Character.isWhitespace('\u2003'));
        System.out.println(Character.isWhitespace('\u001C'));
        System.out.println(Character.isUpperCase('A'));
        System.out.println(Character.isUpperCase('a'));
        System.out.println(Character.isUpperCase('1'));
        System.out.println(Character.isLowerCase('a'));
        System.out.println(Character.isLowerCase('A'));
        System.out.println(Character.isLetterOrDigit('5'));
        System.out.println(Character.isLetterOrDigit('a'));
        System.out.println(Character.isLetterOrDigit('!'));
        System.out.println(Character.isSpaceChar(' '));
        System.out.println(Character.isSpaceChar('\t'));
        System.out.println(Character.isSpaceChar('\u00A0'));
        System.out.println(Character.isAlphabetic('x'));
        System.out.println(Character.isAlphabetic('5'));
    }
}
