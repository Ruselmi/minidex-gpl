public class StringMore {
    public static void main(String[] args) {
        String s = "abracadabra";
        System.out.println(s.indexOf('a', 0));
        System.out.println(s.indexOf('a', 1));
        System.out.println(s.indexOf('a', 3));
        System.out.println(s.indexOf('a', 10));
        System.out.println(s.indexOf('a', 11));
        System.out.println(s.indexOf('a', -5));
        System.out.println(s.indexOf('z', 2));
        System.out.println(s.indexOf('z', -2));
        System.out.println(s.indexOf(0, 0));
        String emoji = "x\uD83D\uDE00y\uD83D\uDE00z";
        System.out.println(emoji.indexOf(0x1F600));
        System.out.println(emoji.indexOf(0x1F600, 2));
        System.out.println(emoji.indexOf(0x1F600, 3));
        System.out.println(emoji.indexOf(0x1F600, 6));
        System.out.println(emoji.indexOf(0x1F600, 7));
        System.out.println(emoji.indexOf(0x1F600, -1));

        System.out.println(s.lastIndexOf('a'));
        System.out.println(s.lastIndexOf('a', 10));
        System.out.println(s.lastIndexOf('a', 8));
        System.out.println(s.lastIndexOf('a', 7));
        System.out.println(s.lastIndexOf('a', 0));
        System.out.println(s.lastIndexOf('a', -1));
        System.out.println(s.lastIndexOf('a', 100));
        System.out.println(s.lastIndexOf('z', 5));
        System.out.println(emoji.lastIndexOf(0x1F600));
        System.out.println(emoji.lastIndexOf(0x1F600, 4));
        System.out.println(emoji.lastIndexOf(0x1F600, 3));
        System.out.println(emoji.lastIndexOf(0x1F600, 2));
        System.out.println(emoji.lastIndexOf(0x1F600, 1));
        System.out.println(emoji.lastIndexOf(0x1F600, 0));
        System.out.println(emoji.lastIndexOf(0x1F600, -1));

        StringBuilder sb = new StringBuilder(32);
        sb.append("hello world");
        System.out.println(sb.length());
        System.out.println(sb.toString());
        try {
            new StringBuilder(-1);
            System.out.println("no");
        } catch (NegativeArraySizeException e) {
            System.out.println("nase");
        }

        sb = new StringBuilder("hello world");
        System.out.println(sb.delete(5, 11).toString());
        sb = new StringBuilder("hello world");
        System.out.println(sb.delete(5, 100).toString());
        sb = new StringBuilder("hello");
        System.out.println(sb.delete(1, 1).toString());
        sb = new StringBuilder("hello");
        System.out.println(sb.delete(5, 5).toString());
        try {
            new StringBuilder("hello").delete(-1, 2);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").delete(4, 2);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").delete(6, 6);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").delete(2, -1);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }

        sb = new StringBuilder("hello");
        sb.setCharAt(0, 'H');
        sb.setCharAt(4, 'O');
        System.out.println(sb.toString());
        System.out.println(sb.length());
        try {
            new StringBuilder("hello").setCharAt(-1, 'x');
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").setCharAt(5, 'x');
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }

        sb = new StringBuilder("hello world");
        System.out.println(sb.substring(6).toString());
        System.out.println(sb.substring(0).toString());
        System.out.println(sb.substring(11).toString());
        System.out.println(sb.substring(2, 5).toString());
        System.out.println(sb.substring(3, 3).toString());
        System.out.println(sb.toString());
        try {
            sb.substring(-1);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            sb.substring(12);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            sb.substring(5, 2);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            sb.substring(0, 12);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            sb.substring(-2, 2);
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }

        sb = new StringBuilder("hello world");
        System.out.println(sb.replace(6, 11, "there").toString());
        sb = new StringBuilder("hello world");
        System.out.println(sb.replace(5, 100, "!").toString());
        sb = new StringBuilder("hello");
        System.out.println(sb.replace(2, 2, "XY").toString());
        sb = new StringBuilder("hello");
        System.out.println(sb.replace(1, 4, "").toString());
        sb = new StringBuilder("hello");
        System.out.println(sb.replace(0, 0, ">").toString());
        System.out.println(sb.replace(1, 2, "a").replace(0, 1, "").toString());
        try {
            new StringBuilder("hello").replace(-1, 2, "x");
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").replace(4, 2, "x");
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").replace(6, 6, "x");
            System.out.println("no");
        } catch (StringIndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            new StringBuilder("hello").replace(1, 2, null);
            System.out.println("no");
        } catch (NullPointerException e) {
            System.out.println("npe");
        }

        sb = new StringBuilder();
        sb.appendCodePoint('A');
        sb.appendCodePoint(0x00E9);
        sb.appendCodePoint(0x1F600);
        System.out.println(sb.length());
        for (int i = 0; i < sb.length(); i++) {
            System.out.print((int) sb.charAt(i) + " ");
        }
        System.out.println();
        System.out.println(sb.charAt(0));
        System.out.println((int) sb.charAt(1));
        System.out.println((int) sb.charAt(2));
        System.out.println((int) sb.charAt(3));
        System.out.println(sb.appendCodePoint('!') == sb);
        try {
            sb.appendCodePoint(-1);
            System.out.println("no");
        } catch (IllegalArgumentException e) {
            System.out.println("iae");
        }
        try {
            sb.appendCodePoint(0x110000);
            System.out.println("no");
        } catch (IllegalArgumentException e) {
            System.out.println("iae");
        }

        char[] cs = new char[] { 'h', 'i', 0x00E9 };
        String v = String.valueOf(cs);
        System.out.println(v.substring(0, 2));
        System.out.println(v.length());
        System.out.println((int) v.charAt(2));
        System.out.println(String.valueOf(new char[0]).length());
        System.out.println(String.valueOf(new char[] { 'a', 'b', 'c', 'd' }, 1, 2));
        System.out.println(String.valueOf(new char[] { 'a', 'b', 'c' }, 0, 3));
        System.out.println(String.valueOf(new char[] { 'a', 'b' }, 2, 0));
        try {
            String.valueOf((char[]) null);
            System.out.println("no");
        } catch (NullPointerException e) {
            System.out.println("npe");
        }
        try {
            String.valueOf(new char[] { 'a', 'b' }, -1, 1);
            System.out.println("no");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("ioobe");
        }
    }
}
