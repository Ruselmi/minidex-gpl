package java.lang.reflect;

public class InvocationTargetException extends ReflectiveOperationException {
    private Throwable target;

    public InvocationTargetException(Throwable target) {
        super(target == null ? null : target.toString());
        this.target = target;
    }

    public Throwable getTargetException() {
        return target;
    }
}
