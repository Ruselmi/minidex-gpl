public class VmFix {
    static int note(String tag, int value) {
        System.out.println("init:" + tag);
        return value;
    }

    static class Base {
        static int baseVal = VmFix.note("Base", 7);
        static int baseSideEffect;
        static {
            baseSideEffect = 21;
        }
    }

    static class Sub extends Base {
        static int subVal = VmFix.note("Sub:" + baseVal, 9);
    }

    static class TagHolder {
        static final String TAG = makeTag();

        static String makeTag() {
            System.out.println("init:TagHolder");
            return "tag-ok";
        }
    }

    static class Counter {
        static int count;

        static {
            count = 42;
        }
    }

    static class Bump {
        static int v = 5;

        static {
            System.out.println("init:Bump");
        }
    }

    static class Holder {
        String s;
        Object o;
        long l;
        double d;
        float f;
        int i;
        boolean z;
        char c;
        byte b;
        int[] arr;
    }

    static String nullString() {
        return null;
    }

    static void section(String name) {
        System.out.println("== " + name);
    }

    static void staticFields() {
        section("static-fields");
        System.out.println("subVal=" + Sub.subVal);
        System.out.println("baseVal=" + Base.baseVal);
        System.out.println("baseSideEffect=" + Base.baseSideEffect);
        System.out.println("tag=" + TagHolder.TAG);
        System.out.println("counter=" + Counter.count);
        Bump.v = Bump.v + 1;
        System.out.println("bump=" + Bump.v);
    }

    static void instanceDefaults() {
        section("instance-defaults");
        Holder h = new Holder();
        System.out.println("s=" + h.s);
        System.out.println("o=" + h.o);
        System.out.println("l=" + h.l);
        System.out.print("d=");
        System.out.println(h.d);
        System.out.print("f=");
        System.out.println(h.f);
        System.out.println("i=" + h.i);
        System.out.println("z=" + h.z);
        System.out.println("c=" + (int) h.c);
        System.out.println("b=" + h.b);
        System.out.println("arrNull=" + (h.arr == null));
    }

    static void arrayCopy() {
        section("arraycopy");
        int[] src = {1, 2, 3};
        int[] dst = new int[3];
        System.arraycopy(src, 0, dst, 1, 2);
        System.out.println("dst=" + dst[0] + "," + dst[1] + "," + dst[2]);
        int[] a = {1, 2, 3, 4, 5};
        System.arraycopy(a, 0, a, 1, 4);
        System.out.println("overlap=" + a[0] + "," + a[1] + "," + a[2] + "," + a[3] + "," + a[4]);
        String[] ss = {"x", "y"};
        Object[] od = new Object[2];
        System.arraycopy(ss, 0, od, 0, 2);
        System.out.println("objs=" + od[0] + "," + od[1]);
        try {
            System.arraycopy(src, 0, dst, 0, 5);
            System.out.println("no-throw-len");
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("caught-aioobe-len");
        }
        try {
            System.arraycopy(src, 2, dst, 0, 2);
            System.out.println("no-throw-src");
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("caught-aioobe-src");
        }
        try {
            System.arraycopy(src, -1, dst, 0, 1);
            System.out.println("no-throw-neg");
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("caught-aioobe-neg");
        }
        try {
            int[] nil = null;
            System.arraycopy(nil, 0, dst, 0, 1);
            System.out.println("no-throw-src-null");
        } catch (NullPointerException e) {
            System.out.println("caught-npe-src");
        }
        try {
            int[] nil = null;
            System.arraycopy(src, 0, nil, 0, 1);
            System.out.println("no-throw-dst-null");
        } catch (NullPointerException e) {
            System.out.println("caught-npe-dst");
        }
    }

    static void stringEqualsAndIndex() {
        section("string");
        String mixed = "a\ud83d\ude00b\u00e9!";
        System.out.println("equals-null-empty=" + "".equals(null));
        System.out.println("equals-null-nonempty=" + mixed.equals(null));
        System.out.println("equals-other-empty=" + "".equals(new Object()));
        System.out.println("equals-builder=" + "abc".equals(new StringBuilder("abc")));
        String built = "ab".concat("c");
        System.out.println("equals-string=" + "abc".equals(built));
        System.out.println("indexOf-b=" + mixed.indexOf("b"));
        System.out.println("indexOf-eacute=" + mixed.indexOf("\u00e9"));
        System.out.println("indexOf-missing=" + mixed.indexOf("z"));
        System.out.println("indexOf-empty=" + mixed.indexOf(""));
        System.out.println("indexOf-from=" + mixed.indexOf("b", 2));
        System.out.println("lastIndexOf-b=" + mixed.lastIndexOf("b"));
        System.out.println("lastIndexOf-eacute=" + mixed.lastIndexOf("\u00e9"));
        System.out.println("lastIndexOf-a=" + mixed.lastIndexOf("a"));
        System.out.println("lastIndexOf-missing=" + mixed.lastIndexOf("z"));
        System.out.println("lastIndexOf-from=" + mixed.lastIndexOf("a", 4));
        String sub = mixed.substring(3);
        System.out.println("substring-after-emoji=" + sub.length() + ":" + (int) sub.charAt(0)
                + "," + (int) sub.charAt(1) + "," + (int) sub.charAt(2));
        try {
            mixed.indexOf(null);
            System.out.println("no-throw-indexof-null");
        } catch (NullPointerException e) {
            System.out.println("caught-npe-indexof");
        }
    }

    static void nullReceivers() {
        section("null-receivers");
        try {
            String s = nullString();
            System.out.println("length=" + s.length());
            System.out.println("no-throw-length");
        } catch (NullPointerException e) {
            System.out.println("caught-npe-length");
        }
        try {
            String s = nullString();
            s.equals("x");
            System.out.println("no-throw-equals");
        } catch (NullPointerException e) {
            System.out.println("caught-npe-equals");
        }
        try {
            int[] a = null;
            System.out.println("len=" + a.length);
            System.out.println("no-throw-arraylength");
        } catch (NullPointerException e) {
            System.out.println("caught-npe-arraylength");
        }
        try {
            int[] a = new int[2];
            System.out.println("v=" + a[5]);
            System.out.println("no-throw-aget");
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("caught-aioobe-aget");
        }
        try {
            int[] a = new int[2];
            a[-1] = 3;
            System.out.println("no-throw-aput");
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("caught-aioobe-aput");
        }
    }

    public static void main(String[] args) {
        staticFields();
        instanceDefaults();
        arrayCopy();
        stringEqualsAndIndex();
        nullReceivers();
    }
}
