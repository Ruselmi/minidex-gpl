abstract class Base {
    protected int x = 3;
    protected String s = "base";
    protected long l = 11L;
    protected boolean z = true;
    protected int untouched;
    protected String nullS;

    protected static int count = 5;
    protected static String label = "static-base";

    Base() {
        x = x + 1;
        s = s + "-ctor";
    }

    int getX() {
        return x;
    }

    String getS() {
        return s;
    }

    long getL() {
        return l;
    }

    boolean getZ() {
        return z;
    }

    void setX(int v) {
        x = v;
    }

    void setS(String v) {
        s = v;
    }

    int bump() {
        x = x + 5;
        return x;
    }

    String describe() {
        return "base:" + x + ":" + s + ":" + l + ":" + z + ":" + untouched + ":" + (nullS == null);
    }

    static int readCount() {
        return count;
    }

    static String readLabel() {
        return label;
    }
}

class Sub extends Base {
    void subMutate() {
        x = 10;
        s = "sub10";
        l = 22L;
        z = false;
        untouched = 9;
        nullS = "now-set";
    }

    void subSetters() {
        setX(31);
        setS("setter-s");
    }

    void subBump() {
        x = x + 100;
    }

    int subReadX() {
        return x;
    }

    String subReadS() {
        return s;
    }

    @Override
    String describe() {
        return "sub:" + x + ":" + s;
    }

    static void staticSubMutate() {
        count = count + 2;
        label = "sub-static";
    }

    static int staticSubRead() {
        return count;
    }

    static String staticSubReadLabel() {
        return label;
    }
}

class Plain extends Base {
}

class Other extends Base {
    void otherMutate() {
        x = 77;
        s = "other";
    }

    int otherReadX() {
        return x;
    }

    String otherReadS() {
        return s;
    }

    @Override
    String describe() {
        return "other:" + x + ":" + s;
    }

    static void staticOtherMutate() {
        count = count + 10;
        label = "other-static";
    }
}

class Shadow extends Base {
    protected int x = 100;
    protected String s = "shadow";

    void shadowMutate() {
        x = 111;
        s = "shadow-mut";
    }

    int shadowReadX() {
        return x;
    }

    String shadowReadS() {
        return s;
    }

    int superX() {
        return super.getX();
    }

    String superS() {
        return super.getS();
    }
}

public class VmField {
    public static void main(String[] args) {
        Base b = new Plain();
        System.out.println("base init:" + b.describe());

        Sub sub = new Sub();
        System.out.println("sub init:" + sub.describe());
        sub.subMutate();
        System.out.println("sub direct:" + sub.describe());
        System.out.println("sub super get:" + sub.getX() + ":" + sub.getS() + ":" + sub.getL() + ":" + sub.getZ());
        sub.subSetters();
        System.out.println("sub setter:" + sub.describe() + ":" + sub.subReadX() + ":" + sub.subReadS());
        System.out.println("sub bump:" + sub.bump() + ":" + sub.getX());
        sub.subBump();
        System.out.println("sub bump2:" + sub.getX() + ":" + sub.bump());

        Base poly = new Sub();
        poly.setX(44);
        poly.setS("poly");
        System.out.println("poly:" + poly.describe() + ":" + poly.getX());

        Other other = new Other();
        System.out.println("other init:" + other.describe());
        other.otherMutate();
        System.out.println("other direct:" + other.describe() + ":" + other.otherReadX() + ":" + other.otherReadS());
        other.setX(88);
        System.out.println("other setter:" + other.otherReadX() + ":" + other.getX());

        Shadow sh = new Shadow();
        System.out.println("shadow init:" + sh.shadowReadX() + ":" + sh.shadowReadS() + ":" + sh.superX() + ":" + sh.superS());
        sh.shadowMutate();
        System.out.println("shadow mut:" + sh.shadowReadX() + ":" + sh.shadowReadS() + ":" + sh.superX() + ":" + sh.superS());
        sh.setX(55);
        System.out.println("shadow super set:" + sh.shadowReadX() + ":" + sh.superX());

        Base baseRef = sh;
        System.out.println("shadow base read:" + baseRef.getX() + ":" + baseRef.getS());
        baseRef.setX(66);
        System.out.println("shadow base write:" + sh.shadowReadX() + ":" + sh.superX());

        System.out.println("static init:" + Base.readCount() + ":" + Base.readLabel());
        Sub.staticSubMutate();
        System.out.println("static sub:" + Base.readCount() + ":" + Base.readLabel() + ":" + Sub.staticSubRead() + ":" + Sub.staticSubReadLabel());
        Other.staticOtherMutate();
        System.out.println("static other:" + Base.readCount() + ":" + Base.readLabel() + ":" + Sub.staticSubRead());

        Base newSub = new Sub();
        newSub.setX(123);
        newSub.bump();
        System.out.println("new sub:" + newSub.getX() + ":" + newSub.getS() + ":" + newSub.getL());

        Base fresh = new Other();
        System.out.println("fresh:" + fresh.getX() + ":" + fresh.getS() + ":" + fresh.describe());
    }
}
