import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;

public class ReflectDemo {
    public int count;
    public static int sCount = 7;
    public String label;

    public ReflectDemo() {
        this(3);
    }

    public ReflectDemo(int c) {
        this.count = c;
    }

    public static int add(int a, int b) {
        return a + b;
    }

    public String greet(String who) {
        return "hi " + who + " " + count;
    }

    public int bump(int d) {
        count += d;
        return count;
    }

    public static void main(String[] args) throws Exception {
        Class c = Class.forName("ReflectDemo");
        System.out.println(c.getName());
        System.out.println(c.getSimpleName());
        System.out.println(c.getCanonicalName());

        try {
            Class.forName("does.not.Exist");
            System.out.println("unexpected");
        } catch (ClassNotFoundException e) {
            System.out.println("cnfe");
        }

        Method add = c.getDeclaredMethod("add", int.class, int.class);
        System.out.println(add.getName());
        System.out.println(add.getDeclaringClass().getName());
        System.out.println(add.getParameterTypes().length);
        System.out.println(add.getParameterTypes()[0].getName());
        System.out.println(add.getReturnType().getName());
        int r = ((Integer) add.invoke(null, new Object[] { Integer.valueOf(4), Integer.valueOf(5) })).intValue();
        System.out.println(r);

        Method greet = c.getMethod("greet", String.class);
        System.out.println(greet.getReturnType().getName());
        System.out.println(greet.getParameterTypes()[0].getName());

        Constructor ctor = c.getDeclaredConstructor(int.class);
        ReflectDemo obj = (ReflectDemo) ctor.newInstance(new Object[] { Integer.valueOf(10) });
        System.out.println(obj.count);
        String g = (String) greet.invoke(obj, new Object[] { "bob" });
        System.out.println(g);

        Method bump = c.getMethod("bump", int.class);
        int rb = ((Integer) bump.invoke(obj, new Object[] { Integer.valueOf(5) })).intValue();
        System.out.println(rb);
        System.out.println(obj.count);

        Constructor def = c.getDeclaredConstructor();
        ReflectDemo obj2 = (ReflectDemo) def.newInstance(null);
        System.out.println(obj2.count);

        Field countF = c.getDeclaredField("count");
        System.out.println(countF.getName());
        System.out.println(countF.getType().getName());
        System.out.println(countF.getDeclaringClass().getName());
        System.out.println(countF.getInt(obj));
        countF.setInt(obj, 42);
        System.out.println(obj.count);
        countF.set(obj, Integer.valueOf(43));
        System.out.println(countF.getInt(obj));
        System.out.println(((Integer) countF.get(obj)).intValue());

        Field labelF = c.getDeclaredField("label");
        labelF.set(obj, "tag");
        System.out.println((String) labelF.get(obj));
        System.out.println(labelF.get(obj));
        System.out.println(labelF.getType().getName());

        Field sF = c.getDeclaredField("sCount");
        System.out.println(sF.getInt(null));
        sF.setInt(null, 9);
        System.out.println(ReflectDemo.sCount);
        System.out.println(((Integer) sF.get(null)).intValue());

        try {
            c.getDeclaredMethod("nope");
            System.out.println("unexpected");
        } catch (NoSuchMethodException e) {
            System.out.println("nsme");
        }
        try {
            c.getDeclaredField("nope");
            System.out.println("unexpected");
        } catch (NoSuchFieldException e) {
            System.out.println("nsfe");
        }

        int n = 0;
        for (Field f : c.getDeclaredFields()) {
            if (f.getName() != null) {
                n++;
            }
        }
        System.out.println(n);
        int mc = 0;
        for (Method m : c.getDeclaredMethods()) {
            if (m.getName() != null) {
                mc++;
            }
        }
        System.out.println(mc);
        int cc = 0;
        for (Constructor k : c.getDeclaredConstructors()) {
            if (k.getDeclaringClass() != null) {
                cc++;
            }
        }
        System.out.println(cc);
    }
}
