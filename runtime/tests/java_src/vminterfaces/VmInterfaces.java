interface Shape {
    int sides();
    default String label() {
        return "shape:" + sides();
    }
}

interface Named {
    String name();
}

interface Drawable extends Shape, Named {
    default String draw() {
        return "draw:" + label() + ":" + name();
    }
}

abstract class Base implements Shape {
    public int baseVal() {
        return 7;
    }
    public String describe() {
        return "base";
    }
}

class Circle extends Base implements Drawable, Named {
    public int sides() {
        return 0;
    }
    public String name() {
        return "circle";
    }
}

class Square extends Base implements Shape {
    public int sides() {
        return 4;
    }
}

class Rect extends Square implements Drawable {
    public String name() {
        return "rect";
    }
}

class Other {
}

public class VmInterfaces {
    static void report(String name, Object o) {
        System.out.println(name + " instanceof Shape:" + (o instanceof Shape));
        System.out.println(name + " instanceof Drawable:" + (o instanceof Drawable));
        System.out.println(name + " instanceof Named:" + (o instanceof Named));
        System.out.println(name + " instanceof Base:" + (o instanceof Base));
        System.out.println(name + " instanceof Square:" + (o instanceof Square));
        System.out.println(name + " instanceof Other:" + (o instanceof Other));
        System.out.println(name + " instanceof Object:" + (o instanceof Object));
        System.out.println(name + " class:" + o.getClass().getName());
    }

    static void castShape(String name, Object o) {
        try {
            Shape s = (Shape) o;
            System.out.println(name + " cast ok:" + s.label());
        } catch (ClassCastException e) {
            System.out.println(name + " cast caught:" + e.getClass().getName());
        }
    }

    public static void main(String[] args) {
        Object[] objs = { new Circle(), new Square(), new Rect(), new Other() };
        String[] names = { "circle", "square", "rect", "other" };
        for (int i = 0; i < objs.length; i++) {
            report(names[i], objs[i]);
            castShape(names[i], objs[i]);
        }
        Circle c = new Circle();
        Drawable d = (Drawable) c;
        System.out.println("circle draw:" + d.draw());
        Shape cs = (Shape) c;
        System.out.println("circle label:" + cs.label());
        Rect r = new Rect();
        Drawable rd = (Drawable) r;
        System.out.println("rect draw:" + rd.draw());
        Shape rs = (Shape) r;
        System.out.println("rect label:" + rs.label());
        Square sq = new Square();
        Shape ss = (Shape) sq;
        System.out.println("square label:" + ss.label());
        System.out.println("base val:" + sq.baseVal() + ":" + sq.describe());
        System.out.println("isInstance Shape:" + Shape.class.isInstance(c) + ":" + Shape.class.isInstance(new Other()));
        System.out.println("isAssignableFrom:" + Shape.class.isAssignableFrom(Circle.class) + ":" + Drawable.class.isAssignableFrom(Rect.class) + ":" + Square.class.isAssignableFrom(Rect.class) + ":" + Named.class.isAssignableFrom(Circle.class) + ":" + Base.class.isAssignableFrom(Circle.class));
        try {
            Drawable bad = (Drawable) sq;
            System.out.println("bad draw:" + bad);
        } catch (ClassCastException e) {
            System.out.println("bad draw caught:" + e.getClass().getName());
        }
        try {
            Object oc = c;
            Other bad2 = (Other) oc;
            System.out.println("bad other:" + bad2);
        } catch (ClassCastException e) {
            System.out.println("bad other caught:" + e.getClass().getName());
        }
    }
}
