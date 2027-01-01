public class StaticInitCase {
    static int counter = init("root", 1);

    static {
        System.out.println("root-block:" + counter);
        counter += 10;
    }

    static int init(String name, int v) {
        System.out.println("init:" + name + "=" + v);
        return v;
    }

    static class Parent {
        static int p = init("parent", 2);

        static {
            System.out.println("parent-block");
        }
    }

    static class Child extends Parent {
        static int c = init("child", 3);

        static {
            System.out.println("child-block:" + p + "," + c);
        }

        static int get() {
            return p + c;
        }
    }

    static class Lazy {
        static final int VALUE = init("lazy", 5);
    }

    interface Constants {
        int A = init("iface", 7);
        int B = A * 2;
    }

    static class Other {
        static int x;

        static {
            x = 42;
            System.out.println("other-init");
        }
    }

    static class GrandChild extends Child {
        static int g = init("grand", 4);
    }

    public static void main(String[] args) {
        System.out.println("main:counter=" + counter);
        System.out.println("child=" + Child.get());
        System.out.println("child-again=" + Child.get());
        System.out.println("lazy-before=" + Lazy.VALUE);
        System.out.println("lazy-after=" + Lazy.VALUE);
        System.out.println("iface=" + Constants.A + ":" + Constants.B);
        System.out.println("other=" + Other.x);
        System.out.println("grand=" + GrandChild.g);
        System.out.println("grand-again=" + GrandChild.get());
        counter = 99;
        System.out.println("counter=" + counter);
        new StaticInitCase().instanceField();
        new StaticInitCase().instanceField();
    }

    int inst = init("inst", 8);

    {
        System.out.println("inst-block:" + inst);
    }

    void instanceField() {
        System.out.println("method:" + inst);
    }
}
