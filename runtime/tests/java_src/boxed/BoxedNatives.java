public class BoxedNatives {
    static int sign(int x) {
        return x < 0 ? -1 : (x > 0 ? 1 : 0);
    }

    public static void main(String[] args) {
        Integer i1 = Integer.valueOf(42);
        Integer i2 = Integer.valueOf(-7);
        Integer i3 = Integer.valueOf("42");
        Integer i4 = Integer.valueOf("2A", 16);
        System.out.println(i1.toString());
        System.out.println(i2.toString());
        System.out.println(i3.toString());
        System.out.println(i4.toString());
        System.out.println(i1.equals(i3));
        System.out.println(i1.equals(i2));
        System.out.println(i1.equals("42"));
        System.out.println(i1.hashCode());
        System.out.println(i2.hashCode());
        System.out.println(i1.compareTo(i2));
        System.out.println(i1.compareTo(i3));
        System.out.println(i2.compareTo(i1));
        try {
            Integer.valueOf("zz");
            System.out.println("bad");
        } catch (NumberFormatException e) {
            System.out.println("nfe");
        }

        Long l1 = Long.valueOf(1234567890123L);
        Long l2 = Long.valueOf("1234567890123");
        Long l3 = Long.valueOf("ff", 16);
        Long lv = Long.valueOf(-1234L);
        System.out.println(l1.toString());
        System.out.println(l2.toString());
        System.out.println(l3.toString());
        System.out.println(l1.equals(l2));
        System.out.println(l1.equals(Long.valueOf(0L)));
        System.out.println(l1.hashCode());
        System.out.println(l1.compareTo(l2));
        System.out.println(l1.compareTo(Long.valueOf(5L)));
        System.out.println(Long.valueOf(5L).compareTo(l1));
        System.out.println(lv.longValue());
        System.out.println(lv.intValue());
        System.out.println(lv.floatValue());
        System.out.println(lv.doubleValue());

        Boolean bt = Boolean.valueOf(true);
        Boolean bf = Boolean.valueOf("false");
        System.out.println(bt.toString());
        System.out.println(bf.toString());
        System.out.println(bt.equals(Boolean.valueOf(true)));
        System.out.println(bt.equals(bf));
        System.out.println(bt.equals("true"));
        System.out.println(bt.hashCode());
        System.out.println(bf.hashCode());
        System.out.println(bt.compareTo(bf));
        System.out.println(bt.compareTo(Boolean.valueOf(true)));

        Float f1 = Float.valueOf(1.5f);
        Float f2 = Float.valueOf(2.0f);
        Float f3 = Float.valueOf("-0.25");
        Float f4 = Float.valueOf("1.5");
        Float fn = Float.valueOf(Float.NaN);
        Float fi = Float.valueOf("Infinity");
        System.out.println(f1.toString());
        System.out.println(f2.toString());
        System.out.println(f3.toString());
        System.out.println(fn.toString());
        System.out.println(fi.toString());
        System.out.println(Float.valueOf(0.0f).toString());
        System.out.println(Float.valueOf(-0.0f).toString());
        System.out.println(f1.equals(f4));
        System.out.println(fn.equals(Float.valueOf(Float.NaN)));
        System.out.println(f1.equals(f2));
        System.out.println(Float.valueOf(0.0f).equals(Float.valueOf(-0.0f)));
        System.out.println(f1.hashCode());
        System.out.println(fn.hashCode());
        System.out.println(f1.compareTo(f2));
        System.out.println(fn.compareTo(f1));
        System.out.println(fn.compareTo(fn));
        System.out.println(Float.valueOf(0.0f).compareTo(Float.valueOf(-0.0f)));

        Double d1 = Double.valueOf(1.5);
        Double d2 = Double.valueOf(2.0);
        Double d3 = Double.valueOf("-0.25");
        Double d4 = Double.valueOf("1.5");
        Double dn = Double.valueOf(Double.NaN);
        System.out.println(d1.toString());
        System.out.println(d2.toString());
        System.out.println(d3.toString());
        System.out.println(dn.toString());
        System.out.println(Double.valueOf(-0.0).toString());
        System.out.println(d1.equals(d4));
        System.out.println(dn.equals(Double.valueOf(Double.NaN)));
        System.out.println(d1.equals(d2));
        System.out.println(d1.hashCode());
        System.out.println(dn.hashCode());
        System.out.println(d1.compareTo(d2));
        System.out.println(dn.compareTo(d1));
        System.out.println(dn.compareTo(dn));
        System.out.println(Double.valueOf(0.0).compareTo(Double.valueOf(-0.0)));

        Number ni = Integer.valueOf(-42);
        Number nl = Long.valueOf(1234L);
        Number nf = Float.valueOf(1.5f);
        Number nd = Double.valueOf(-2.75);
        System.out.println(ni.intValue());
        System.out.println(ni.longValue());
        System.out.println(ni.floatValue());
        System.out.println(ni.doubleValue());
        System.out.println(nl.intValue());
        System.out.println(nl.longValue());
        System.out.println(nl.floatValue());
        System.out.println(nl.doubleValue());
        System.out.println(nf.intValue());
        System.out.println(nf.longValue());
        System.out.println(nf.floatValue());
        System.out.println(nf.doubleValue());
        System.out.println(nd.intValue());
        System.out.println(nd.longValue());
        System.out.println(nd.floatValue());
        System.out.println(nd.doubleValue());
        System.out.println(i1.longValue());
        System.out.println(i1.floatValue());
        System.out.println(i1.doubleValue());
        System.out.println(f1.intValue());
        System.out.println(d1.intValue());

        Comparable ci = i1;
        Comparable cl = l2;
        Comparable cb = bt;
        Comparable cf = f1;
        Comparable cd = d1;
        System.out.println(ci.compareTo(i2));
        System.out.println(ci.compareTo(i3));
        System.out.println(cl.compareTo(Long.valueOf("1234567890123")));
        System.out.println(cb.compareTo(bf));
        System.out.println(cf.compareTo(f2));
        System.out.println(cd.compareTo(d2));
        Comparable cs = "apple";
        System.out.println(sign(cs.compareTo("banana")));
        System.out.println(((Comparable) "apple").compareTo("apple"));
        System.out.println("apple".compareTo("apricot"));

        int[] ia = new int[3];
        String as = ia.toString();
        System.out.println(as.startsWith("[I@"));
        System.out.println(as.equals("[I@" + Integer.toHexString(ia.hashCode())));
        System.out.println(ia.equals(ia));
        System.out.println(ia.equals(new int[3]));
        System.out.println(ia.hashCode() == ia.hashCode());
        String[] sa = new String[2];
        String ss = sa.toString();
        System.out.println(ss.startsWith("[Ljava.lang.String;@"));
        System.out.println(sa.equals(sa));
        System.out.println(sa.equals(new String[2]));
        Object oa = ia;
        System.out.println(oa.toString().startsWith("[I@"));
        Object boxed = Integer.valueOf(7);
        System.out.println(boxed.toString());
    }
}
