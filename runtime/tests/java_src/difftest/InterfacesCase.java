public class InterfacesCase {
    interface Shape {
        String name();

        int area();

        default String describe() {
            return name() + ":" + area();
        }
    }

    interface Printable {
        default String printTag() {
            return "printable";
        }
    }

    static abstract class Base implements Shape {
        protected int scale;

        Base(int scale) {
            this.scale = scale;
        }

        public abstract int area();

        public String name() {
            return getClass().getSimpleName();
        }
    }

    static class Square extends Base implements Printable {
        int side;

        Square(int side) {
            super(1);
            this.side = side;
        }

        public int area() {
            return side * side * scale;
        }

        public String name() {
            return "Square";
        }
    }

    static class Rect extends Base {
        int w, h;

        Rect(int w, int h) {
            super(2);
            this.w = w;
            this.h = h;
        }

        public int area() {
            return w * h * scale;
        }

        public String name() {
            return "rect";
        }
    }

    interface Op {
        int apply(int x);

        default Op twice() {
            return x -> apply(apply(x));
        }
    }

    static int callArea(Shape s) {
        return s.area();
    }

    public static void main(String[] args) {
        Shape sq = new Square(3);
        Shape rc = new Rect(2, 5);
        System.out.println(sq.name() + ":" + sq.area());
        System.out.println(rc.name() + ":" + rc.area());
        System.out.println(callArea(sq) + ":" + callArea(rc));
        System.out.println(sq instanceof Shape);
        System.out.println(sq instanceof Base);
        System.out.println(sq instanceof Square);
        System.out.println(sq instanceof Rect);
        System.out.println(sq instanceof Printable);
        System.out.println(rc instanceof Printable);
        System.out.println(((Printable) sq).printTag());
        System.out.println(sq.describe());
        System.out.println(rc.describe());
        Object[] shapes = {sq, rc, new Square(1)};
        int total = 0;
        for (Object o : shapes) {
            total += ((Shape) o).area();
        }
        System.out.println(total);
        Shape nul = null;
        System.out.println(nul instanceof Shape);

        Op inc = x -> x + 1;
        Op plus3 = inc.twice().twice();
        System.out.println(plus3.apply(0) + ":" + inc.apply(10));

        Shape anon = new Shape() {
            public String name() {
                return "anon";
            }

            public int area() {
                return 42;
            }
        };
        System.out.println(anon.name() + ":" + anon.area() + ":" + anon.describe());
    }
}
