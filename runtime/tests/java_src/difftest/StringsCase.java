public class StringsCase {
    public static void main(String[] args) {
        String s = "Hello, World";
        System.out.println(s.length());
        System.out.println(s.charAt(7));
        System.out.println(s.indexOf('o') + ":" + s.lastIndexOf('o'));
        System.out.println(s.indexOf("World") + ":" + s.indexOf("xyz"));
        System.out.println(s.substring(7));
        System.out.println(s.substring(0, 5));
        System.out.println(s.toUpperCase());
        System.out.println(s.toLowerCase());
        System.out.println(s.replace('o', '0'));
        System.out.println(s.replace("World", "DEX"));
        System.out.println("  pad  ".trim());
        System.out.println(s.startsWith("Hell") + ":" + s.endsWith("rld"));
        System.out.println(s.contains("lo,"));
        System.out.println("a,b,,c".split(",").length);
        String[] parts = "x:y:z".split(":");
        System.out.println(parts[0] + parts[1] + parts[2]);
        System.out.println(s.equals("Hello, World") + ":" + s.equalsIgnoreCase("hello, world"));
        System.out.println("abc".compareTo("abd"));
        System.out.println("abc".compareTo("abc") + ":" + "abd".compareTo("abc"));
        System.out.println(String.valueOf(123) + String.valueOf(1.5) + String.valueOf(true) + String.valueOf('c'));
        System.out.println(Integer.valueOf("77") + 1);
        System.out.println("".isEmpty() + ":" + "x".isEmpty());
        System.out.println(String.valueOf(new char[] {'d', 'e', 'x'}));

        StringBuilder sb = new StringBuilder();
        sb.append("ab").append(12).append('c').append(1.5);
        System.out.println(sb.toString());
        sb.insert(1, "-");
        System.out.println(sb.toString());
        sb.reverse();
        System.out.println(sb.toString());
        System.out.println(sb.toString() + ":" + sb.length());
        sb.setCharAt(0, 'X');
        System.out.println(sb.charAt(0));
        System.out.println(sb.substring(1));
        System.out.println(sb.toString().indexOf("X"));

        String acc = "";
        for (int i = 0; i < 5; i++) {
            acc = acc + i + ";";
        }
        System.out.println(acc);
        System.out.println(("" + 1 + 2) + ":" + (1 + 2 + ""));
        System.out.println("abc".hashCode() + ":" + "".hashCode());
        System.out.println("a".concat("b").concat("c"));
        System.out.println("aaa".replace("aa", "b"));
        System.out.println("Hello".regionMatches(1, "ell", 0, 3));
        System.out.println("Hello".toCharArray().length);
        System.out.println("  x".trim().length());
        System.out.println("abc".substring(3).length());
    }
}
