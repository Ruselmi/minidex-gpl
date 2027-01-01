public class Unicode {
    static char hexDigit(int v) {
        if (v < 10) {
            return (char) ('0' + v);
        }
        return (char) ('a' + (v - 10));
    }

    static String dump(String s) {
        StringBuilder b = new StringBuilder();
        b.append(s.length()).append(':');
        for (int i = 0; i < s.length(); i++) {
            int c = s.charAt(i);
            b.append(hexDigit((c >> 12) & 15));
            b.append(hexDigit((c >> 8) & 15));
            b.append(hexDigit((c >> 4) & 15));
            b.append(hexDigit(c & 15));
        }
        return b.toString();
    }

    public static void main(String[] args) {
        String ascii = "hello";
        String accented = "h\u00e9llo";
        String emoji = "\ud83d\ude00";
        String mixed = "a\ud83d\ude00b\u00e9!";

        System.out.println("length_ascii=" + ascii.length());
        System.out.println("length_accented=" + accented.length());
        System.out.println("length_emoji=" + emoji.length());
        System.out.println("length_mixed=" + mixed.length());
        System.out.println("dump_ascii=" + dump(ascii));
        System.out.println("dump_accented=" + dump(accented));
        System.out.println("dump_emoji=" + dump(emoji));
        System.out.println("dump_mixed=" + dump(mixed));

        System.out.println("charAt_ascii_1=" + (int) ascii.charAt(1));
        System.out.println("charAt_accented_1=" + (int) accented.charAt(1));
        System.out.println("charAt_emoji_0=" + (int) emoji.charAt(0));
        System.out.println("charAt_emoji_1=" + (int) emoji.charAt(1));
        System.out.println("charAt_mixed_2=" + (int) mixed.charAt(2));

        System.out.println("equals_true=" + ascii.equals("hello"));
        System.out.println("equals_false=" + ascii.equals("world"));
        System.out.println("equals_accented=" + accented.equals("h\u00e9llo"));
        System.out.println("equals_accented_false=" + accented.equals("hello"));
        System.out.println("equals_emoji=" + emoji.equals("\ud83d\ude00"));
        System.out.println("equals_null_nonempty=" + ascii.equals(null));
        System.out.println("equals_null_empty=" + "".equals(null));

        System.out.println("hash_ascii=" + ascii.hashCode());
        System.out.println("hash_accented=" + accented.hashCode());
        System.out.println("hash_emoji=" + emoji.hashCode());
        System.out.println("hash_mixed=" + mixed.hashCode());
        String joined = "a".concat("\ud83d\ude00b\u00e9!");
        System.out.println("hash_joined_equals=" + joined.equals(mixed));
        System.out.println("hash_joined_consistent=" + (joined.hashCode() == mixed.hashCode()));

        System.out.println("substring_ascii=" + dump(ascii.substring(1, 4)));
        System.out.println("substring_accented=" + dump(accented.substring(1, 3)));
        System.out.println("substring_emoji=" + dump(emoji.substring(0, 2)));
        System.out.println("substring_open=" + dump(mixed.substring(3)));
        System.out.println("substring_empty=" + dump(mixed.substring(3, 3)));

        System.out.println("indexOf_ascii=" + ascii.indexOf("ll"));
        System.out.println("indexOf_accented=" + accented.indexOf("l"));
        System.out.println("indexOf_missing=" + accented.indexOf("z"));
        System.out.println("indexOf_emoji=" + mixed.indexOf("\ud83d\ude00"));
        System.out.println("indexOf_empty=" + mixed.indexOf(""));
        System.out.println("indexOf_after_emoji=" + mixed.indexOf("b"));
        System.out.println("indexOf_accented_after_emoji=" + mixed.indexOf("\u00e9"));

        System.out.println("startsWith_ascii=" + ascii.startsWith("he"));
        System.out.println("startsWith_accented=" + accented.startsWith("h\u00e9"));
        System.out.println("startsWith_emoji=" + mixed.startsWith("a\ud83d\ude00"));
        System.out.println("startsWith_false=" + mixed.startsWith("b"));
        System.out.println("endsWith_ascii=" + ascii.endsWith("lo"));
        System.out.println("endsWith_accented=" + accented.endsWith("\u00e9llo"));
        System.out.println("endsWith_emoji=" + mixed.endsWith("b\u00e9!"));
        System.out.println("endsWith_false=" + ascii.endsWith("he"));

        System.out.println("concat_ascii=" + dump("foo".concat("bar")));
        System.out.println("concat_accented=" + dump(accented.concat("!")));
        System.out.println("concat_emoji=" + dump(mixed.concat("\ud83d\ude00")));
        System.out.println("concat_empty=" + dump("".concat("x")));

        System.out.println("valueOf_int=" + String.valueOf(42));
        System.out.println("valueOf_int_neg=" + String.valueOf(-1234567890));
        System.out.println("valueOf_long=" + String.valueOf(9000000000L));
        System.out.println("valueOf_long_neg=" + String.valueOf(-9876543210L));
        System.out.println("valueOf_char_ascii=" + dump(String.valueOf('A')));
        System.out.println("valueOf_char_accented=" + dump(String.valueOf('\u00e9')));

        StringBuilder sb = new StringBuilder();
        sb.append("h\u00e9").append('!').append(42).append('-').append("\ud83d\ude00");
        System.out.println("builder_text=" + dump(sb.toString()));
        System.out.println("builder_length=" + sb.length());
        StringBuilder sb2 = new StringBuilder("ab\ud83d\ude00");
        sb2.append("c");
        System.out.println("builder_init=" + dump(sb2.toString()));
        StringBuilder sb3 = new StringBuilder();
        sb3.append(9000000000L).append('-').append(-9876543210L);
        System.out.println("builder_long=" + dump(sb3.toString()));
    }
}
