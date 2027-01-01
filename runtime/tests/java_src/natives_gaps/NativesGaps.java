public class NativesGaps {
    static class Box implements Cloneable {
        int v;
        String name;

        Box(int v, String name) {
            this.v = v;
            this.name = name;
        }

        Box copy() throws CloneNotSupportedException {
            return (Box) super.clone();
        }
    }

    public static void main(String[] args) throws Exception {
        String s = "hello";
        CharSequence cs = "world";
        StringBuilder sb = new StringBuilder();
        sb.append(s);
        sb.append(' ');
        sb.append(cs);
        sb.append('-');
        sb.append(1.5f);
        sb.append(',');
        sb.append(2.25d);
        sb.append('!');
        System.out.println(sb.toString());

        CharSequence fromSb = new StringBuilder("abcdef");
        System.out.println(fromSb.length());
        System.out.println(fromSb.subSequence(2, 5));
        System.out.println(cs.subSequence(1, 4));
        System.out.println(s.subSequence(1, 3).toString());
        System.out.println("abc".subSequence(0, 3));
        try {
            s.subSequence(2, 1);
            System.out.println("bad");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }
        try {
            s.subSequence(0, 9);
            System.out.println("bad");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("sioobe");
        }

        StringBuilder nulls = new StringBuilder("x");
        nulls.append((CharSequence) null);
        System.out.println(nulls.toString());

        StringBuilder floats = new StringBuilder();
        floats.append(0.0f).append(' ').append(-0.0f).append(' ');
        floats.append(1.0f / 0.0f).append(' ').append(0.0d / 0.0d);
        System.out.println(floats.toString());

        int[] a = {1, 2, 3};
        int[] b = a.clone();
        b[1] = 20;
        System.out.println(a[1] + " " + b[1] + " " + (a != b));
        System.out.println(a instanceof Cloneable);

        String[] names = {"a", "b"};
        String[] copy = names.clone();
        copy[0] = "z";
        System.out.println(names[0] + " " + copy[0] + " " + (names[0] != copy[0]));
        Object[] objs = {a, null, names};
        Object[] objsCopy = objs.clone();
        System.out.println((objsCopy[0] == a) + " " + (objsCopy[1] == null) + " " + (objsCopy[2] == names));

        char[] ch = {'x', 'y'};
        char[] ch2 = ch.clone();
        ch2[0] = 'q';
        System.out.println(String.valueOf(ch) + " " + String.valueOf(ch2));

        Box box = new Box(7, "n");
        Box cbox = box.copy();
        System.out.println(cbox.v + " " + cbox.name + " " + (box != cbox) + " " + (box.name == cbox.name));
    }
}
