public class VmRef {
    static class Box {
        int v;

        Box(int v) {
            this.v = v;
        }
    }

    static String nullString() {
        return null;
    }

    static void stringIdentity(String[] args) {
        System.out.println("== string-identity");
        String lit = "abc";
        String lit2 = "abc";
        String made = new String("abc");
        String made2 = new String("abc");
        System.out.println("lit==lit2:" + (lit == lit2));
        System.out.println("lit==made:" + (lit == made));
        System.out.println("made==made2:" + (made == made2));
        System.out.println("lit!=made:" + (lit != made));
        System.out.println("lit.equals(made):" + lit.equals(made));
        String dyn = "a" + args.length;
        String dyn2 = "a" + args.length;
        System.out.println("dyn==dyn2:" + (dyn == dyn2));
        System.out.println("dyn.equals(dyn2):" + dyn.equals(dyn2));
    }

    static void nullEquality() {
        System.out.println("== null-equality");
        String n1 = nullString();
        String n2 = null;
        String s = "x";
        System.out.println("n1==null:" + (n1 == null));
        System.out.println("n1!=null:" + (n1 != null));
        System.out.println("n1==n2:" + (n1 == n2));
        System.out.println("n1!=n2:" + (n1 != n2));
        System.out.println("n1==s:" + (n1 == s));
        System.out.println("s==null:" + (s == null));
        System.out.println("s!=null:" + (s != null));
        System.out.println("null==null:" + (null == null));
    }

    static void arrayIdentity() {
        System.out.println("== array-identity");
        int[] a = new int[2];
        int[] b = new int[2];
        int[] c = a;
        System.out.println("a==b:" + (a == b));
        System.out.println("a==c:" + (a == c));
        System.out.println("a!=b:" + (a != b));
        System.out.println("a!=c:" + (a != c));
        Object[] oa = new Object[] { a, b };
        System.out.println("oa0==a:" + (oa[0] == a));
        System.out.println("oa0==b:" + (oa[0] == b));
        System.out.println("oa1==b:" + (oa[1] == b));
        String[] sa = new String[] { "x" };
        Object[] ob = sa;
        System.out.println("ob==sa:" + (ob == sa));
    }

    static void objectIdentity() {
        System.out.println("== object-identity");
        Box x = new Box(1);
        Box y = x;
        Box z = new Box(1);
        System.out.println("x==y:" + (x == y));
        System.out.println("x==z:" + (x == z));
        System.out.println("x!=z:" + (x != z));
        Box nul = null;
        System.out.println("nul==null:" + (nul == null));
        System.out.println("x==null:" + (x == null));
    }

    static void intAndBoolean() {
        System.out.println("== int-boolean");
        int i = 1, j = 1, k = 2;
        boolean t = true, f = false;
        System.out.println("i==j:" + (i == j));
        System.out.println("i==k:" + (i == k));
        System.out.println("i!=k:" + (i != k));
        System.out.println("i<k:" + (i < k));
        System.out.println("t==f:" + (t == f));
        System.out.println("t!=f:" + (t != f));
        System.out.println("t==(i==j):" + (t == (i == j)));
        System.out.println("f==(i==k):" + (f == (i == k)));
        if (t) {
            System.out.println("if-t");
        }
        if (!f) {
            System.out.println("if-not-f");
        }
        boolean computed = i == j;
        if (computed) {
            System.out.println("if-computed");
        }
    }

    static void longs() {
        System.out.println("== long");
        long big = 1L << 40;
        long zero = 0L;
        long neg = -5L;
        System.out.println("big==0:" + (big == 0));
        System.out.println("big!=0:" + (big != 0));
        System.out.println("zero==0:" + (zero == 0));
        System.out.println("zero!=0:" + (zero != 0));
        System.out.println("big==(1L<<40):" + (big == (1L << 40)));
        System.out.println("big!=zero:" + (big != zero));
        if (big != 0) {
            System.out.println("if-big");
        }
        if (zero == 0) {
            System.out.println("if-zero");
        }
        if (neg < 0) {
            System.out.println("if-neg");
        }
    }

    static int hostAdd(int a, int b) {
        return a + b;
    }

    static void hostThrow() {
        throw new RuntimeException("boom");
    }

    static void hostStartOnly() {
        Thread t = new Thread() {
            public void run() {
                System.out.println("worker-ran");
            }
        };
        t.start();
        System.out.println("host-after-start");
    }

    static void hostStartJoin() {
        Thread t = new Thread() {
            public void run() {
                System.out.println("worker-begin");
                System.out.println("worker-end");
            }
        };
        t.start();
        try {
            t.join();
        } catch (InterruptedException e) {
            System.out.println("interrupted");
        }
        System.out.println("host-joined");
    }

    public static void main(String[] args) {
        stringIdentity(args);
        nullEquality();
        arrayIdentity();
        objectIdentity();
        intAndBoolean();
        longs();
    }
}
