import java.lang.annotation.Annotation;
import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import java.lang.reflect.AnnotatedElement;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.Method;

@Retention(RetentionPolicy.RUNTIME)
@interface Tag {
    String value();
}

@Tag("cls")
public class AnnotationDemo {
    @Tag("fld")
    public int x;

    @Tag("ctor")
    public AnnotationDemo() {
    }

    @Tag("mth")
    public void run() {
    }

    static void show(String label, AnnotatedElement e, Class<? extends Annotation> a) {
        System.out.println(label + " present=" + e.isAnnotationPresent(a)
                + " ann=" + (e.getAnnotation(a) == null ? "null" : "nonnull")
                + " decl=" + e.getDeclaredAnnotations().length
                + " all=" + e.getAnnotations().length);
    }

    public static void main(String[] args) throws Exception {
        Class<?> c = Class.forName("AnnotationDemo");
        Class<? extends Annotation> t = Tag.class;
        show("class", c, t);
        Method m = c.getDeclaredMethod("run");
        show("method", m, t);
        Field f = c.getDeclaredField("x");
        show("field", f, t);
        Constructor<?> k = c.getDeclaredConstructor();
        show("ctor", k, t);
    }
}
