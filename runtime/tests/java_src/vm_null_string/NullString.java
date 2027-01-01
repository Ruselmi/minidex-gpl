public class NullString {
    public static void main(String[] args) {
        Object o = null;
        String s = null;
        Integer zero = Integer.valueOf(0);

        System.out.println(String.valueOf(o));
        System.out.println(String.valueOf((Object) null));
        System.out.println(String.valueOf(s));
        System.out.println(String.valueOf(0));
        System.out.println(String.valueOf((Integer) null));
        System.out.println(String.valueOf(zero));
        System.out.println(String.valueOf(new char[] { 'a', 'b' }));
        try {
            System.out.println(String.valueOf((char[]) null));
        } catch (NullPointerException e) {
            System.out.println("valueOf-chars-npe");
        }

        System.out.println("x" + o);
        System.out.println("x" + s);
        System.out.println("x" + (Object) null);
        System.out.println("x" + 0);
        System.out.println(0 + "x");
        System.out.println("x" + zero);
        System.out.println(s + "y");
        System.out.println("ab".concat("cd"));

        System.out.println(String.format("%s|%s|%s", o, 0, zero));
        System.out.println(String.format("%s", (Object) null));

        StringBuilder sb = new StringBuilder();
        sb.append((Object) null).append('|').append((String) null).append('|')
                .append(0).append('|').append(zero).append('|').append(o);
        System.out.println(sb.toString());

        StringBuffer sbuf = new StringBuffer();
        sbuf.append((Object) null).append('|').append((String) null).append('|')
                .append(0).append('|').append(zero).append('|').append(o);
        System.out.println(sbuf.toString());

        System.out.println((Object) null);
        System.out.println((String) null);
        System.out.println(o);
        System.out.println(0);
        System.out.println(zero);
        System.out.print((Object) null);
        System.out.println("!");
    }
}
